using CodeWalker.GameFiles;

namespace GtaFormats;

/// <summary>Opening RPF7 archives and addressing entries by "a/b/inner.rpf/c" paths.</summary>
internal static class Archive
{
    public const uint Rpf7Magic = 0x52504637; // 'RPF7'
    public const uint Rsc7Magic = 0x37435352; // 'RSC7'

    public sealed record Opened(RpfFile Rpf, List<string> Warnings);

    /// <summary>Encryption name as used by the protocol.</summary>
    public static string EncryptionName(RpfEncryption e) => e switch
    {
        RpfEncryption.OPEN => "open",
        RpfEncryption.AES => "aes",
        RpfEncryption.NG => "ng",
        RpfEncryption.NONE => "none",
        _ => "ng", // CodeWalker treats unknown values as NG
    };

    public static bool NeedsKeys(RpfEncryption e) => e is not (RpfEncryption.OPEN or RpfEncryption.NONE);

    /// <summary>Reads the 16-byte RPF7 header. Returns null when the file is not an RPF7 archive.</summary>
    public static (uint EntryCount, RpfEncryption Encryption)? ReadHeader(string path)
    {
        using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
        Span<byte> h = stackalloc byte[16];
        if (fs.ReadAtLeast(h, 16, throwOnEndOfStream: false) < 16) return null;
        var magic = BitConverter.ToUInt32(h[..4]);
        if (magic != Rpf7Magic) return null;
        return (BitConverter.ToUInt32(h.Slice(4, 4)), (RpfEncryption)BitConverter.ToUInt32(h.Slice(12, 4)));
    }

    /// <summary>
    /// Opens and scans an archive (and nested archives). <paramref name="nameForKeys"/> overrides the file
    /// name used for NG decryption (NG keys depend on the archive's file name), e.g. for a renamed copy.
    /// </summary>
    public static Opened Open(Session s, string path, string? nameForKeys = null)
    {
        if (!File.Exists(path)) throw Errors.NotFound(path);
        var hdr = ReadHeader(path) ?? throw new GfException("rpf.bad_header", $"{path} is not an RPF7 archive");
        if (NeedsKeys(hdr.Encryption)) s.RequireKeys(path);

        // relpath must be relative: CodeWalker skips nested archives whose path contains ":" (IsValidPath).
        var rpf = new RpfFile(path, Path.GetFileName(path));
        if (nameForKeys is not null)
        {
            rpf.Name = nameForKeys;
            rpf.NameLower = nameForKeys.ToLowerInvariant();
        }
        var warnings = new List<string>();
        rpf.ScanStructure(null, e => warnings.Add(e));
        if (rpf.LastException is not null || rpf.Root is null || rpf.AllEntries is null)
        {
            var msg = rpf.LastException?.Message ?? "unreadable table of contents";
            throw new GfException("rpf.bad_header", $"{path}: cannot read the table of contents: {msg}");
        }
        return new Opened(rpf, warnings.Select(CleanWarning).ToList());
    }

    private static string CleanWarning(string w)
    {
        // CodeWalker logs "path: <exception.ToString()>" - keep the first line only.
        var nl = w.IndexOf('\n');
        return (nl < 0 ? w : w[..nl]).Trim();
    }

    public static string[] SplitEntryPath(string entry)
    {
        var parts = entry.Replace('\\', '/').Split('/', StringSplitOptions.RemoveEmptyEntries);
        return parts;
    }

    public sealed record Resolved(RpfFile Owner, RpfEntry Entry);

    /// <summary>Finds an entry (file, dir, or nested archive file) by its protocol path. Null when absent.</summary>
    public static Resolved? Resolve(RpfFile root, string entryPath)
    {
        var segs = SplitEntryPath(entryPath);
        if (segs.Length == 0) return new Resolved(root, root.Root);
        var cur = root;
        var dir = root.Root;
        for (int i = 0; i < segs.Length; i++)
        {
            var seg = segs[i];
            bool last = i == segs.Length - 1;
            var d = dir.Directories.FirstOrDefault(x => Eq(x.Name, seg));
            if (d is not null)
            {
                if (last) return new Resolved(cur, d);
                dir = d;
                continue;
            }
            var f = dir.Files.FirstOrDefault(x => Eq(x.Name, seg));
            if (f is null) return null;
            if (last) return new Resolved(cur, f);
            var child = cur.FindChildArchive(f);
            if (child?.Root is null) return null;
            cur = child;
            dir = child.Root;
        }
        return null;
    }

    /// <summary>
    /// Returns the directory that should contain <paramref name="segs"/>[..^1], creating missing
    /// directories. Walks into nested archives.
    /// </summary>
    public static (RpfFile Owner, RpfDirectoryEntry Dir) EnsureParentDir(RpfFile root, string[] segs, Action<RpfFile> beforeWrite)
    {
        var cur = root;
        var dir = root.Root;
        for (int i = 0; i < segs.Length - 1; i++)
        {
            var seg = segs[i];
            var d = dir.Directories.FirstOrDefault(x => Eq(x.Name, seg));
            if (d is not null) { dir = d; continue; }
            var f = dir.Files.FirstOrDefault(x => Eq(x.Name, seg));
            if (f is not null)
            {
                var child = cur.FindChildArchive(f);
                if (child?.Root is null)
                    throw new GfException("rpf.entry_not_found", $"{string.Join('/', segs[..(i + 1)])} is a file, not a directory or archive");
                cur = child;
                dir = child.Root;
                continue;
            }
            beforeWrite(cur);
            dir = RpfFile.CreateDirectory(dir, seg);
        }
        return (cur, dir);
    }

    public static bool Eq(string? a, string? b) => string.Equals(a, b, StringComparison.OrdinalIgnoreCase);

    /// <summary>
    /// CodeWalker can only write NG-encrypted tables of contents with keys it does not load, so (like
    /// CodeWalker and OpenIV) an archive chain that contains NG archives is switched to OPEN before editing.
    /// </summary>
    public static void PrepareForWrite(RpfFile owner)
    {
        for (var f = owner; f is not null; f = f.Parent)
        {
            if (f.Encryption is not (RpfEncryption.OPEN or RpfEncryption.NONE or RpfEncryption.AES))
            {
                RpfFile.EnsureValidEncryption(owner, null, false);
                return;
            }
        }
    }

    /// <summary>A resource entry as a standalone file: RSC7 header + the stored (compressed) data.</summary>
    public static byte[] ReadResourceRaw(RpfResourceFileEntry e, Session s)
    {
        var file = e.File;
        using var fs = new FileStream(file.GetPhysicalFilePath(), FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
        if (e.FileSize < 16) throw new GfException("rpf.entry_unreadable", $"{e.Name}: resource entry is too small");
        fs.Position = file.StartPos + (long)e.FileOffset * 512 + 16;
        var data = new byte[e.FileSize - 16];
        fs.ReadExactly(data);
        if (e.IsEncrypted)
        {
            s.RequireKeys(e.Name);
            data = file.IsAESEncrypted ? GTACrypto.DecryptAES(data) : GTACrypto.DecryptNG(data, e.Name, e.FileSize);
        }
        return CodeWalker.GameFiles.ResourceBuilder.AddResourceHeader(e, data);
    }

    /// <summary>A binary entry's plain (decrypted, decompressed) bytes.</summary>
    public static byte[] ReadBinary(RpfBinaryFileEntry e, Session s)
    {
        if (e.IsEncrypted) s.RequireKeys(e.Name);
        var file = e.File;
        using var br = new BinaryReader(new FileStream(file.GetPhysicalFilePath(), FileMode.Open, FileAccess.Read, FileShare.ReadWrite));
        if (e.GetFileSize() == 0) return Array.Empty<byte>();
        var data = file.ExtractFileBinary(e, br);
        if (data is null) throw new GfException("rpf.entry_unreadable", $"{e.Name}: cannot decrypt/decompress");
        return data;
    }

    /// <summary>
    /// Entry data in the form CodeWalker's file loaders expect: resources decompressed without header
    /// (with the resource entry carrying the page flags), binary files plain.
    /// </summary>
    public static byte[] ReadForLoad(RpfFileEntry e, Session s)
    {
        if (e is RpfBinaryFileEntry be) return ReadBinary(be, s);
        if (e is RpfResourceFileEntry re)
        {
            var raw = ReadResourceRaw(re, s);
            var body = new byte[raw.Length - 16];
            Buffer.BlockCopy(raw, 16, body, 0, body.Length);
            try { return CodeWalker.GameFiles.ResourceBuilder.Decompress(body); }
            catch (Exception ex) { throw new GfException("rpf.entry_unreadable", $"{e.Name}: cannot decompress resource: {ex.Message}"); }
        }
        throw new GfException("rpf.entry_unreadable", $"{e.Name}: unknown entry type");
    }
}
