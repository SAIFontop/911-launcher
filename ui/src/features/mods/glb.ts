/**
 * Minimal glTF-binary reader for the weapon preview (the sidecar's `ydr.to_gltf` output):
 * triangle meshes, float positions, u8/u16/u32 indices, node transforms ignored.
 * Returns flat-shaded triangles ready for WebGL, centered and scaled to fit a unit sphere.
 */
export interface Mesh {
  positions: Float32Array;
  normals: Float32Array;
  triangles: number;
}

const MAGIC = 0x46546c67;
const JSON_CHUNK = 0x4e4f534a;
const BIN_CHUNK = 0x004e4942;

interface Accessor {
  bufferView?: number;
  byteOffset?: number;
  componentType: number;
  count: number;
  type: string;
}
interface BufferView {
  byteOffset?: number;
  byteLength: number;
  byteStride?: number;
}
interface Gltf {
  accessors?: Accessor[];
  bufferViews?: BufferView[];
  meshes?: { primitives: { attributes: Record<string, number>; indices?: number; mode?: number }[] }[];
}

export function base64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function bytesToBase64(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

export function parseGlb(bytes: Uint8Array): Mesh {
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (bytes.byteLength < 20 || dv.getUint32(0, true) !== MAGIC) throw new Error("not a GLB file");
  let off = 12;
  let json: Gltf | null = null;
  let bin: DataView | null = null;
  while (off + 8 <= bytes.byteLength) {
    const len = dv.getUint32(off, true);
    const type = dv.getUint32(off + 4, true);
    const body = bytes.subarray(off + 8, off + 8 + len);
    if (type === JSON_CHUNK) json = JSON.parse(new TextDecoder().decode(body)) as Gltf;
    else if (type === BIN_CHUNK) bin = new DataView(body.buffer, body.byteOffset, body.byteLength);
    off += 8 + len;
  }
  if (!json || !bin) throw new Error("GLB without JSON or BIN chunk");
  const g = json;
  const b = bin;
  const acc = (i: number) => {
    const a = g.accessors?.[i];
    if (!a || a.bufferView == null) throw new Error(`accessor ${i}`);
    const bv = g.bufferViews![a.bufferView];
    return { a, base: (bv.byteOffset ?? 0) + (a.byteOffset ?? 0), stride: bv.byteStride };
  };
  const tris: number[] = [];
  for (const m of g.meshes ?? []) {
    for (const p of m.primitives) {
      if (p.mode != null && p.mode !== 4) continue;
      const pos = acc(p.attributes.POSITION);
      if (pos.a.componentType !== 5126 || pos.a.type !== "VEC3") continue;
      const stride = pos.stride ?? 12;
      const vert = (i: number) => {
        const o = pos.base + i * stride;
        return [b.getFloat32(o, true), b.getFloat32(o + 4, true), b.getFloat32(o + 8, true)];
      };
      let idx: number[];
      if (p.indices != null) {
        const ix = acc(p.indices);
        const size = ix.a.componentType === 5125 ? 4 : ix.a.componentType === 5123 ? 2 : 1;
        const st = ix.stride ?? size;
        idx = Array.from({ length: ix.a.count }, (_, i) => {
          const o = ix.base + i * st;
          return size === 4 ? b.getUint32(o, true) : size === 2 ? b.getUint16(o, true) : b.getUint8(o);
        });
      } else idx = Array.from({ length: pos.a.count }, (_, i) => i);
      for (let i = 0; i + 2 < idx.length; i += 3) for (const k of [idx[i], idx[i + 1], idx[i + 2]]) tris.push(...vert(k));
    }
  }
  if (!tris.length) throw new Error("no triangles");
  // Center + scale to radius 1.
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < tris.length; i += 3)
    for (let k = 0; k < 3; k++) {
      min[k] = Math.min(min[k], tris[i + k]);
      max[k] = Math.max(max[k], tris[i + k]);
    }
  const c = [0, 1, 2].map((k) => (min[k] + max[k]) / 2);
  const r = Math.max(1e-6, ...[0, 1, 2].map((k) => (max[k] - min[k]) / 2)) * Math.SQRT2;
  const positions = new Float32Array(tris.length);
  for (let i = 0; i < tris.length; i += 3) for (let k = 0; k < 3; k++) positions[i + k] = (tris[i + k] - c[k]) / r;
  const normals = new Float32Array(tris.length);
  for (let i = 0; i < positions.length; i += 9) {
    const [ax, ay, az, bx, by, bz, cx, cy, cz] = positions.subarray(i, i + 9);
    const ux = bx - ax, uy = by - ay, uz = bz - az, vx = cx - ax, vy = cy - ay, vz = cz - az;
    let nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
    const l = Math.hypot(nx, ny, nz) || 1;
    nx /= l; ny /= l; nz /= l;
    for (let k = 0; k < 3; k++) normals.set([nx, ny, nz], i + k * 3);
  }
  return { positions, normals, triangles: positions.length / 9 };
}

/** Writes a GLB from boxes (mock data and tests). Each box: center [x,y,z], size [w,h,d]. */
export function boxesGlb(boxes: { c: [number, number, number]; s: [number, number, number] }[]): Uint8Array {
  const pos: number[] = [];
  const ind: number[] = [];
  for (const { c, s } of boxes) {
    const base = pos.length / 3;
    for (let i = 0; i < 8; i++) pos.push(c[0] + ((i & 1 ? 1 : -1) * s[0]) / 2, c[1] + ((i & 2 ? 1 : -1) * s[1]) / 2, c[2] + ((i & 4 ? 1 : -1) * s[2]) / 2);
    // faces (outward winding)
    for (const [a, b2, c2, d] of [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]) ind.push(base + a, base + b2, base + c2, base + a, base + c2, base + d);
  }
  const posBytes = new Uint8Array(new Float32Array(pos).buffer);
  const indBytes = new Uint8Array(new Uint16Array(ind).buffer);
  const pad = (n: number) => (4 - (n % 4)) % 4;
  const binLen = posBytes.length + indBytes.length + pad(indBytes.length);
  const gltf = {
    asset: { version: "2.0", generator: "911 Launcher mock" },
    buffers: [{ byteLength: binLen }],
    bufferViews: [
      { buffer: 0, byteOffset: 0, byteLength: posBytes.length },
      { buffer: 0, byteOffset: posBytes.length, byteLength: indBytes.length },
    ],
    accessors: [
      { bufferView: 0, componentType: 5126, count: pos.length / 3, type: "VEC3" },
      { bufferView: 1, componentType: 5123, count: ind.length, type: "SCALAR" },
    ],
    meshes: [{ primitives: [{ attributes: { POSITION: 0 }, indices: 1 }] }],
  };
  let jsonBytes = new TextEncoder().encode(JSON.stringify(gltf));
  const jp = pad(jsonBytes.length);
  if (jp) jsonBytes = new Uint8Array([...jsonBytes, ...new Array(jp).fill(0x20)]);
  const total = 12 + 8 + jsonBytes.length + 8 + binLen;
  const out = new Uint8Array(total);
  const dv = new DataView(out.buffer);
  dv.setUint32(0, MAGIC, true);
  dv.setUint32(4, 2, true);
  dv.setUint32(8, total, true);
  dv.setUint32(12, jsonBytes.length, true);
  dv.setUint32(16, JSON_CHUNK, true);
  out.set(jsonBytes, 20);
  let o = 20 + jsonBytes.length;
  dv.setUint32(o, binLen, true);
  dv.setUint32(o + 4, BIN_CHUNK, true);
  o += 8;
  out.set(posBytes, o);
  out.set(indBytes, o + posBytes.length);
  return out;
}
