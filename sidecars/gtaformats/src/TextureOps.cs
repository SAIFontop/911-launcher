using System.Buffers.Binary;
using System.IO.Compression;
using System.Text.Json.Nodes;
using CodeWalker.GameFiles;

namespace GtaFormats;

internal static class TextureOps
{
    private static YtdFile LoadYtd(Session s, Params p)
    {
        var src = Source.Load(s, p);
        if (src.Entry is not RpfResourceFileEntry)
            throw new GfException("ytd.decode_failed", $"{src.Name} is not a resource file (no RSC7 header)");
        try
        {
            var ytd = RpfFile.GetFile<YtdFile>(src.Entry, src.Data);
            if (ytd?.TextureDict is null) throw new GfException("ytd.decode_failed", $"{src.Name}: no texture dictionary");
            return ytd;
        }
        catch (GfException) { throw; }
        catch (Exception ex)
        {
            throw new GfException("ytd.decode_failed", $"{src.Name}: {ex.GetType().Name}: {ex.Message}");
        }
    }

    private static IEnumerable<Texture> Textures(YtdFile ytd) =>
        ytd.TextureDict.Textures?.data_items?.Where(t => t is not null) ?? Enumerable.Empty<Texture>();

    public static JsonNode List(Session s, Params p)
    {
        var ytd = LoadYtd(s, p);
        var arr = new JsonArray();
        foreach (var t in Textures(ytd))
        {
            arr.Add(new JsonObject
            {
                ["name"] = t.Name,
                ["width"] = (int)t.Width,
                ["height"] = (int)t.Height,
                ["format"] = t.Format.ToString(),
                ["mips"] = (int)t.Levels,
                ["size"] = t.Data?.FullData?.LongLength ?? 0,
            });
        }
        return new JsonObject { ["textures"] = arr };
    }

    public static JsonNode Export(Session s, Params p)
    {
        var outPath = p.FilePath("out");
        s.EnsureWritable(outPath);
        var name = p.String("texture");
        int mip = p.Int("mip", 0);
        if (mip < 0) throw Errors.BadParams("'mip' must be >= 0");

        var ytd = LoadYtd(s, p);
        var tex = Textures(ytd).FirstOrDefault(t => string.Equals(t.Name, name, StringComparison.OrdinalIgnoreCase))
            ?? throw new GfException("ytd.texture_not_found", $"texture '{name}' is not in the dictionary");
        if (mip >= Math.Max(1, (int)tex.Levels)) throw Errors.BadParams($"'mip' {mip} out of range (texture has {tex.Levels} levels)");

        int w = Math.Max(1, tex.Width >> mip), h = Math.Max(1, tex.Height >> mip);
        byte[]? bgra;
        try { bgra = CodeWalker.Utils.DDSIO.GetPixels(tex, mip); }
        catch (Exception ex) { throw new GfException("ytd.decode_failed", $"{tex.Name} ({tex.Format}): {ex.Message}"); }
        if (bgra is null || bgra.Length < w * h * 4)
            throw new GfException("ytd.decode_failed", $"{tex.Name}: format {tex.Format} cannot be decoded");

        // DDSIO returns BGRA rows; PNG wants RGBA.
        var rgba = new byte[w * h * 4];
        for (int i = 0; i < w * h; i++)
        {
            rgba[i * 4 + 0] = bgra[i * 4 + 2];
            rgba[i * 4 + 1] = bgra[i * 4 + 1];
            rgba[i * 4 + 2] = bgra[i * 4 + 0];
            rgba[i * 4 + 3] = bgra[i * 4 + 3];
        }
        RpfOps.WriteFile(outPath, Png.Encode(rgba, w, h));
        return new JsonObject { ["out"] = outPath, ["width"] = w, ["height"] = h };
    }
}

/// <summary>Minimal PNG encoder: 8-bit RGBA, filter 0, zlib via <see cref="ZLibStream"/>.</summary>
internal static class Png
{
    private static readonly uint[] CrcTable = BuildCrcTable();

    public static byte[] Encode(byte[] rgba, int width, int height)
    {
        using var ms = new MemoryStream();
        ms.Write([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);

        var ihdr = new byte[13];
        BinaryPrimitives.WriteInt32BigEndian(ihdr.AsSpan(0), width);
        BinaryPrimitives.WriteInt32BigEndian(ihdr.AsSpan(4), height);
        ihdr[8] = 8;  // bit depth
        ihdr[9] = 6;  // colour type RGBA
        ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0;
        WriteChunk(ms, "IHDR", ihdr);

        using (var raw = new MemoryStream())
        {
            using (var z = new ZLibStream(raw, CompressionLevel.Optimal, leaveOpen: true))
            {
                int stride = width * 4;
                for (int y = 0; y < height; y++)
                {
                    z.WriteByte(0); // filter: none
                    z.Write(rgba, y * stride, stride);
                }
            }
            WriteChunk(ms, "IDAT", raw.ToArray());
        }
        WriteChunk(ms, "IEND", Array.Empty<byte>());
        return ms.ToArray();
    }

    private static void WriteChunk(Stream s, string type, byte[] data)
    {
        Span<byte> len = stackalloc byte[4];
        BinaryPrimitives.WriteInt32BigEndian(len, data.Length);
        s.Write(len);
        var typeBytes = System.Text.Encoding.ASCII.GetBytes(type);
        s.Write(typeBytes);
        s.Write(data);
        uint crc = Crc32(typeBytes, 0xFFFFFFFFu);
        crc = Crc32(data, crc) ^ 0xFFFFFFFFu;
        Span<byte> c = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32BigEndian(c, crc);
        s.Write(c);
    }

    private static uint Crc32(ReadOnlySpan<byte> data, uint crc)
    {
        foreach (var b in data) crc = CrcTable[(crc ^ b) & 0xFF] ^ (crc >> 8);
        return crc;
    }

    private static uint[] BuildCrcTable()
    {
        var t = new uint[256];
        for (uint n = 0; n < 256; n++)
        {
            uint c = n;
            for (int k = 0; k < 8; k++) c = (c & 1) != 0 ? 0xEDB88320u ^ (c >> 1) : c >> 1;
            t[n] = c;
        }
        return t;
    }
}
