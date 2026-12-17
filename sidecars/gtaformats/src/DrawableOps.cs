using System.Text;
using System.Text.Json.Nodes;
using CodeWalker.GameFiles;

namespace GtaFormats;

/// <summary>YDR → binary glTF 2.0 (.glb): positions, normals, first UV set, indices. Z-up → Y-up.</summary>
internal static class DrawableOps
{
    public static JsonNode ToGltf(Session s, Params p)
    {
        var outPath = p.FilePath("out");
        s.EnsureWritable(outPath);
        var lod = (p.OptString("lod") ?? "high").ToLowerInvariant();
        if (lod is not ("high" or "med" or "low" or "vlow")) throw Errors.BadParams($"unknown lod '{lod}' (high, med, low, vlow)");

        var src = Source.Load(s, p);
        if (src.Entry is not RpfResourceFileEntry)
            throw new GfException("ydr.convert_failed", $"{src.Name} is not a resource file (no RSC7 header)");
        Drawable? drawable;
        try
        {
            drawable = RpfFile.GetFile<YdrFile>(src.Entry, src.Data)?.Drawable;
        }
        catch (Exception ex)
        {
            throw new GfException("ydr.convert_failed", $"{src.Name}: {ex.GetType().Name}: {ex.Message}");
        }
        if (drawable is null) throw new GfException("ydr.convert_failed", $"{src.Name}: not a drawable");

        var models = lod switch
        {
            "med" => drawable.DrawableModels?.Med,
            "low" => drawable.DrawableModels?.Low,
            "vlow" => drawable.DrawableModels?.VLow,
            _ => drawable.DrawableModels?.High,
        };
        if (models is null || models.Length == 0)
            throw new GfException("ydr.no_geometry", $"{src.Name} has no '{lod}' LOD models");

        var glb = new GlbBuilder();
        int meshCount = 0;
        long vertices = 0, triangles = 0;
        try
        {
            foreach (var model in models)
            {
                if (model?.Geometries is null) continue;
                var prims = new JsonArray();
                foreach (var geom in model.Geometries)
                {
                    var prim = glb.AddGeometry(geom, out int vc, out int tc);
                    if (prim is null) continue;
                    prims.Add(prim);
                    vertices += vc;
                    triangles += tc;
                }
                if (prims.Count == 0) continue;
                glb.AddMesh($"model_{meshCount}", prims);
                meshCount++;
            }
        }
        catch (GfException) { throw; }
        catch (Exception ex)
        {
            throw new GfException("ydr.convert_failed", $"{src.Name}: {ex.GetType().Name}: {ex.Message}");
        }
        if (meshCount == 0) throw new GfException("ydr.no_geometry", $"{src.Name}: no readable geometry in the '{lod}' LOD");

        var bytes = glb.Build(Path.GetFileNameWithoutExtension(src.Name));
        RpfOps.WriteFile(outPath, bytes);
        return new JsonObject { ["out"] = outPath, ["meshes"] = meshCount, ["vertices"] = vertices, ["triangles"] = triangles };
    }

    private sealed class GlbBuilder
    {
        private readonly MemoryStream _bin = new();
        private readonly JsonArray _bufferViews = new();
        private readonly JsonArray _accessors = new();
        private readonly JsonArray _meshes = new();
        private readonly JsonArray _materials = new();
        private readonly Dictionary<object, int> _materialIndex = new(ReferenceEqualityComparer.Instance);
        private readonly object _noShader = new();

        private const int Float = 5126, UShort = 5123, UInt = 5125;
        private const int ArrayBuffer = 34962, ElementArrayBuffer = 34963;

        public void AddMesh(string name, JsonArray primitives) =>
            _meshes.Add(new JsonObject { ["name"] = name, ["primitives"] = primitives });

        public JsonObject? AddGeometry(DrawableGeometry geom, out int vertexCount, out int triCount)
        {
            vertexCount = 0; triCount = 0;
            var vd = geom?.VertexData;
            var info = vd?.Info;
            var idx = geom?.IndexBuffer?.Indices;
            if (vd?.VertexBytes is null || info is null || idx is null || idx.Length < 3 || vd.VertexCount == 0) return null;

            int n = vd.VertexCount;
            int stride = vd.VertexStride > 0 ? vd.VertexStride : info.Stride;
            var vb = vd.VertexBytes;
            if ((long)n * stride > vb.Length) return null;

            var pos = ReadComponent(vb, info, stride, n, (int)VertexSemantics.Position, 3);
            if (pos is null) return null;
            var nrm = ReadComponent(vb, info, stride, n, (int)VertexSemantics.Normal, 3);
            var uv = ReadComponent(vb, info, stride, n, (int)VertexSemantics.TexCoord0, 2);

            // GTA is Z-up, glTF is Y-up: (x, y, z) → (x, z, -y)
            ZupToYup(pos);
            if (nrm is not null) { ZupToYup(nrm); NormalizeAll(nrm); }

            var attrs = new JsonObject();
            var (min, max) = Bounds(pos);
            attrs["POSITION"] = AddFloatAccessor(pos, n, "VEC3", min, max);
            if (nrm is not null) attrs["NORMAL"] = AddFloatAccessor(nrm, n, "VEC3", null, null);
            if (uv is not null) attrs["TEXCOORD_0"] = AddFloatAccessor(uv, n, "VEC2", null, null);

            int triIndices = idx.Length - idx.Length % 3;
            int maxIdx = 0;
            for (int i = 0; i < triIndices; i++) if (idx[i] > maxIdx) maxIdx = idx[i];
            if (maxIdx >= n) throw new GfException("ydr.convert_failed", $"index {maxIdx} out of range ({n} vertices)");
            int indicesAccessor = AddIndexAccessor(idx, triIndices);

            var prim = new JsonObject
            {
                ["attributes"] = attrs,
                ["indices"] = indicesAccessor,
                ["mode"] = 4,
                ["material"] = MaterialFor(geom!),
            };
            vertexCount = n;
            triCount = triIndices / 3;
            return prim;
        }

        private int MaterialFor(DrawableGeometry geom)
        {
            object key = (object?)geom.Shader ?? _noShader;
            if (_materialIndex.TryGetValue(key, out var mi)) return mi;
            string name = geom.Shader is { } sh
                ? MetaXml.HashString(sh.Name) + (sh.FileName.Hash != 0 ? " (" + MetaXml.HashString(sh.FileName) + ")" : "")
                : "default";
            mi = _materials.Count;
            _materials.Add(new JsonObject
            {
                ["name"] = name,
                ["pbrMetallicRoughness"] = new JsonObject
                {
                    ["baseColorFactor"] = new JsonArray(0.8, 0.8, 0.8, 1.0),
                    ["metallicFactor"] = 0.0,
                    ["roughnessFactor"] = 0.8,
                },
                ["doubleSided"] = false,
            });
            _materialIndex[key] = mi;
            return mi;
        }

        /// <summary>Reads a vertex component as floats (count per vertex). Null if absent/unsupported.</summary>
        private static float[]? ReadComponent(byte[] vb, VertexDeclaration info, int stride, int n, int semantic, int count)
        {
            if (((info.Flags >> semantic) & 1) == 0) return null;
            var type = info.GetComponentType(semantic);
            int off = info.GetComponentOffset(semantic);
            var outp = new float[n * count];
            for (int v = 0; v < n; v++)
            {
                int o = v * stride + off;
                for (int c = 0; c < count; c++)
                {
                    float val;
                    switch (type)
                    {
                        case VertexComponentType.Float:
                            val = c < 1 ? BitConverter.ToSingle(vb, o) : 0f; break;
                        case VertexComponentType.Float2:
                            val = c < 2 ? BitConverter.ToSingle(vb, o + c * 4) : 0f; break;
                        case VertexComponentType.Float3:
                        case VertexComponentType.Float4:
                            val = BitConverter.ToSingle(vb, o + c * 4); break;
                        case VertexComponentType.Half2:
                            val = c < 2 ? (float)BitConverter.ToHalf(vb, o + c * 2) : 0f; break;
                        case VertexComponentType.Half4:
                            val = (float)BitConverter.ToHalf(vb, o + c * 2); break;
                        case VertexComponentType.RGBA8SNorm:
                            val = Math.Max((sbyte)vb[o + c] / 127f, -1f); break;
                        case VertexComponentType.Colour:
                        case VertexComponentType.UByte4:
                            val = vb[o + c] / 255f * 2f - 1f; break;
                        default:
                            return null;
                    }
                    outp[v * count + c] = val;
                }
            }
            return outp;
        }

        private static void ZupToYup(float[] a)
        {
            for (int i = 0; i + 2 < a.Length; i += 3)
            {
                float y = a[i + 1], z = a[i + 2];
                a[i + 1] = z;
                a[i + 2] = -y;
            }
        }

        private static void NormalizeAll(float[] a)
        {
            for (int i = 0; i + 2 < a.Length; i += 3)
            {
                float x = a[i], y = a[i + 1], z = a[i + 2];
                float l = MathF.Sqrt(x * x + y * y + z * z);
                if (l > 1e-8f) { a[i] = x / l; a[i + 1] = y / l; a[i + 2] = z / l; }
                else { a[i] = 0; a[i + 1] = 1; a[i + 2] = 0; }
            }
        }

        private static (float[] Min, float[] Max) Bounds(float[] pos)
        {
            var min = new[] { float.MaxValue, float.MaxValue, float.MaxValue };
            var max = new[] { float.MinValue, float.MinValue, float.MinValue };
            for (int i = 0; i + 2 < pos.Length; i += 3)
                for (int c = 0; c < 3; c++)
                {
                    if (pos[i + c] < min[c]) min[c] = pos[i + c];
                    if (pos[i + c] > max[c]) max[c] = pos[i + c];
                }
            return (min, max);
        }

        private int AddBufferView(ReadOnlySpan<byte> data, int target)
        {
            Align(4);
            int offset = (int)_bin.Length;
            _bin.Write(data);
            _bufferViews.Add(new JsonObject { ["buffer"] = 0, ["byteOffset"] = offset, ["byteLength"] = data.Length, ["target"] = target });
            return _bufferViews.Count - 1;
        }

        private void Align(int n)
        {
            while (_bin.Length % n != 0) _bin.WriteByte(0);
        }

        private int AddFloatAccessor(float[] data, int count, string type, float[]? min, float[]? max)
        {
            var bytes = new byte[data.Length * 4];
            Buffer.BlockCopy(data, 0, bytes, 0, bytes.Length);
            int view = AddBufferView(bytes, ArrayBuffer);
            var acc = new JsonObject { ["bufferView"] = view, ["componentType"] = Float, ["count"] = count, ["type"] = type };
            if (min is not null && max is not null)
            {
                acc["min"] = new JsonArray(min.Select(f => (JsonNode?)JsonValue.Create(f)).ToArray());
                acc["max"] = new JsonArray(max.Select(f => (JsonNode?)JsonValue.Create(f)).ToArray());
            }
            _accessors.Add(acc);
            return _accessors.Count - 1;
        }

        private int AddIndexAccessor(ushort[] idx, int count)
        {
            var bytes = new byte[count * 2];
            Buffer.BlockCopy(idx, 0, bytes, 0, bytes.Length);
            int view = AddBufferView(bytes, ElementArrayBuffer);
            _accessors.Add(new JsonObject { ["bufferView"] = view, ["componentType"] = UShort, ["count"] = count, ["type"] = "SCALAR" });
            return _accessors.Count - 1;
        }

        public byte[] Build(string name)
        {
            Align(4);
            var nodes = new JsonArray();
            var sceneNodes = new JsonArray();
            for (int i = 0; i < _meshes.Count; i++)
            {
                nodes.Add(new JsonObject { ["name"] = _meshes[i]!["name"]!.GetValue<string>(), ["mesh"] = i });
                sceneNodes.Add(i);
            }
            var gltf = new JsonObject
            {
                ["asset"] = new JsonObject { ["version"] = "2.0", ["generator"] = $"gtaformats {ProtocolInfo.Version} (CodeWalker {ProtocolInfo.CodeWalker})" },
                ["scene"] = 0,
                ["scenes"] = new JsonArray(new JsonObject { ["name"] = name, ["nodes"] = sceneNodes }),
                ["nodes"] = nodes,
                ["meshes"] = _meshes,
                ["materials"] = _materials,
                ["accessors"] = _accessors,
                ["bufferViews"] = _bufferViews,
                ["buffers"] = new JsonArray(new JsonObject { ["byteLength"] = _bin.Length }),
            };
            var json = Encoding.UTF8.GetBytes(gltf.ToJsonString());
            int jsonPadded = (json.Length + 3) & ~3;
            int binLen = (int)_bin.Length; // already 4-aligned
            int total = 12 + 8 + jsonPadded + 8 + binLen;

            using var ms = new MemoryStream(total);
            using var w = new BinaryWriter(ms);
            w.Write(0x46546C67u); // 'glTF'
            w.Write(2u);
            w.Write((uint)total);
            w.Write((uint)jsonPadded);
            w.Write(0x4E4F534Au); // 'JSON'
            w.Write(json);
            for (int i = json.Length; i < jsonPadded; i++) w.Write((byte)0x20);
            w.Write((uint)binLen);
            w.Write(0x004E4942u); // 'BIN\0'
            w.Write(_bin.GetBuffer(), 0, binLen);
            w.Flush();
            return ms.ToArray();
        }
    }
}
