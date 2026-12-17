import { useEffect, useRef } from "react";
import { cn } from "@/design";
import type { Mesh } from "./glb";

const VS = `
attribute vec3 p; attribute vec3 n;
uniform mat4 m; uniform float aspect;
varying vec3 vn; varying float vz;
void main() {
  vec4 w = m * vec4(p, 1.0);
  vn = mat3(m) * n;
  vz = w.z;
  gl_Position = vec4(w.x / aspect * 0.82, w.y * 0.82, w.z * 0.4, 1.0);
}`;
const FS = `
precision mediump float;
varying vec3 vn; varying float vz;
void main() {
  vec3 nn = normalize(vn);
  float key = abs(dot(nn, normalize(vec3(-0.4, 0.7, 0.6))));
  float rim = pow(1.0 - abs(nn.z), 3.0);
  vec3 base = vec3(0.62, 0.65, 0.72) * (0.18 + 0.72 * key);
  vec3 col = base + vec3(0.18, 0.48, 1.0) * rim * 0.55 + vec3(1.0, 0.18, 0.33) * max(0.0, -nn.x) * rim * 0.35;
  gl_FragColor = vec4(col * (0.85 - vz * 0.15), 1.0);
}`;

function compile(gl: WebGLRenderingContext, type: number, src: string) {
  const s = gl.createShader(type)!;
  gl.shaderSource(s, src);
  gl.compileShader(s);
  return s;
}

/** Turntable of a weapon mesh: raw WebGL (no 3D library in the project), drag to rotate. */
export function GlbView({ mesh, className, label }: { mesh: Mesh; className?: string; label: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const gl = canvas?.getContext("webgl", { antialias: true, alpha: true, preserveDrawingBuffer: true });
    if (!canvas || !gl) return;
    const prog = gl.createProgram()!;
    gl.attachShader(prog, compile(gl, gl.VERTEX_SHADER, VS));
    gl.attachShader(prog, compile(gl, gl.FRAGMENT_SHADER, FS));
    gl.linkProgram(prog);
    gl.useProgram(prog);
    const buf = (data: Float32Array, name: string) => {
      const b = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, b);
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
      const loc = gl.getAttribLocation(prog, name);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, 3, gl.FLOAT, false, 0, 0);
    };
    buf(mesh.positions, "p");
    buf(mesh.normals, "n");
    gl.enable(gl.DEPTH_TEST);
    const uM = gl.getUniformLocation(prog, "m");
    const uA = gl.getUniformLocation(prog, "aspect");
    let yaw = 0.6;
    let pitch = -0.25;
    let dragging = false;
    let last = [0, 0];
    let raf = 0;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const draw = () => {
      const dpr = window.devicePixelRatio || 1;
      const w = canvas.clientWidth * dpr;
      const h = canvas.clientHeight * dpr;
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      gl.viewport(0, 0, w, h);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      const cy = Math.cos(yaw), sy = Math.sin(yaw), cp = Math.cos(pitch), sp = Math.sin(pitch);
      // R = Rx(pitch) * Ry(yaw), column-major
      gl.uniformMatrix4fv(uM, false, new Float32Array([cy, sp * sy, -cp * sy, 0, 0, cp, sp, 0, sy, -sp * cy, cp * cy, 0, 0, 0, 0, 1]));
      gl.uniform1f(uA, w / Math.max(1, h));
      gl.drawArrays(gl.TRIANGLES, 0, mesh.positions.length / 3);
      if (!dragging && !reduce) yaw += 0.006;
      raf = requestAnimationFrame(draw);
    };
    const down = (e: PointerEvent) => {
      dragging = true;
      last = [e.clientX, e.clientY];
      canvas.setPointerCapture(e.pointerId);
    };
    const move = (e: PointerEvent) => {
      if (!dragging) return;
      yaw += (e.clientX - last[0]) * 0.01;
      pitch = Math.max(-1.4, Math.min(1.4, pitch + (e.clientY - last[1]) * 0.01));
      last = [e.clientX, e.clientY];
    };
    const up = () => (dragging = false);
    canvas.addEventListener("pointerdown", down);
    canvas.addEventListener("pointermove", move);
    canvas.addEventListener("pointerup", up);
    draw();
    return () => {
      cancelAnimationFrame(raf);
      canvas.removeEventListener("pointerdown", down);
      canvas.removeEventListener("pointermove", move);
      canvas.removeEventListener("pointerup", up);
    };
  }, [mesh]);
  return <canvas ref={ref} aria-label={label} className={cn("h-full w-full cursor-grab active:cursor-grabbing", className)} />;
}
