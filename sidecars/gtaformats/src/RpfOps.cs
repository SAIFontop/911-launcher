using System.IO.Compression;
using System.Text.Json.Nodes;
using CodeWalker.GameFiles;

namespace GtaFormats;

internal static class RpfOps
{
    // ---------------------------------------------------------------- rpf.list

    public static JsonNode List(Session s, Params p)
    {
        var path = p.FilePath("path");
        bool recursive = p.Bool("recursive", true);
        var opened = Archive.Open(s, path);
        var rpf = opened.Rpf;
        var entries = new JsonArray();
        Walk(rpf, rpf.Root, "", recursive, entries, opened.Warnings);

        var result = new JsonObject
        {
            ["path"] = path,
            ["encryption"] = Archive.EncryptionName(rpf.Encryption),
            ["entry_count"] = entries.Count,
            ["entries"] = entries,
        };
        if (opened.Warnings.Count > 0) result["warnings"] = new JsonArray(opened.Warnings.Select(w => (JsonNode?)w).ToArray());
        return result;
    }

    private static void Walk(RpfFile rpf, RpfDirectoryEntry dir, string prefix, bool recursive, JsonArray output, List<string> warnings)
    {
        foreach (var e in ChildrenInOrder(rpf, dir))
        {
            var path = prefix + e.Name;
            switch (e)
            {
                case RpfDirectoryEntry d:
                    output.Add(new JsonObject { ["path"] = path, ["kind"] = "dir" });
                    Walk(rpf, d, path + "/", recursive, output, warnings);
                    break;
                case RpfBinaryFileEntry b when b.NameLower.EndsWith(".rpf") && rpf.FindChildArchive(b) is { } child:
                    output.Add(new JsonObject
                    {
                        ["path"] = path,
                        ["kind"] = "rpf",
                        ["size"] = b.GetFileSize(),
                        ["encryption"] = Archive.EncryptionName(child.Encryption),
                    });
                    if (recursive && child.Root is not null) Walk(child, child.Root, path + "/", recursive, output, warnings);
                    break;
                case RpfBinaryFileEntry b:
                    if (b.NameLower.EndsWith(".rpf"))
                    {
                        // nested archive that could not be scanned (e.g. encrypted and no keys): listed as rpf without contents
                        output.Add(new JsonObject { ["path"] = path, ["kind"] = "rpf", ["size"] = b.GetFileSize(), ["encryption"] = null });
                        break;
                    }
                    output.Add(new JsonObject
                    {
                        ["path"] = path,
                        ["kind"] = "file",
                        ["size"] = (long)b.FileUncompressedSize,
                        ["stored_size"] = b.GetFileSize(),
                        ["compressed"] = b.FileSize > 0,
                        ["encrypted"] = b.IsEncrypted,
                    });
                    break;
                case RpfResourceFileEntry r:
                    output.Add(new JsonObject
                    {
                        ["path"] = path,
                        ["kind"] = "resource",
                        ["size"] = (long)r.SystemSize + r.GraphicsSize,
                        ["stored_size"] = (long)r.FileSize,
                        ["compressed"] = true,
                        ["encrypted"] = r.IsEncrypted,
                        ["resource_type"] = r.Version,
                        ["resource_version"] = r.Version,
                    });
                    break;
            }
        }
    }

    /// <summary>The direct children of <paramref name="dir"/> in table-of-contents order.</summary>
    private static IEnumerable<RpfEntry> ChildrenInOrder(RpfFile rpf, RpfDirectoryEntry dir)
    {
        var all = rpf.AllEntries;
        long start = dir.EntriesIndex, end = start + dir.EntriesCount;
        if (start >= 0 && end <= all.Count && end - start == dir.Directories.Count + dir.Files.Count)
        {
            for (int i = (int)start; i < end; i++) yield return all[i];
            yield break;
        }
        foreach (var e in dir.Directories.Cast<RpfEntry>().Concat(dir.Files).OrderBy(e => e.Name, StringComparer.Ordinal))
            yield return e;
    }

    // ---------------------------------------------------------------- rpf.extract

    public static JsonNode Extract(Session s, Params p)
    {
        var path = p.FilePath("path");
        var entryPath = p.String("entry");
        var outPath = p.FilePath("out");
        s.EnsureWritable(outPath);

        var rpf = Archive.Open(s, path).Rpf;
        var res = Archive.Resolve(rpf, entryPath) ?? throw EntryNotFound(entryPath);
        string kind;
        byte[] data;
        switch (res.Entry)
        {
            case RpfDirectoryEntry:
                throw new GfException("rpf.entry_is_dir", $"{entryPath} is a directory");
            case RpfResourceFileEntry r:
                data = Archive.ReadResourceRaw(r, s);
                kind = "resource";
                break;
            case RpfBinaryFileEntry b:
                data = Archive.ReadBinary(b, s);
                kind = b.NameLower.EndsWith(".rpf") && res.Owner.FindChildArchive(b) is not null ? "rpf" : "file";
                break;
            default:
                throw new GfException("rpf.entry_unreadable", $"{entryPath}: unknown entry type");
        }
        WriteFile(outPath, data);
        return new JsonObject { ["out"] = outPath, ["size"] = data.LongLength, ["kind"] = kind };
    }

    public static void WriteFile(string outPath, byte[] data)
    {
        var dir = Path.GetDirectoryName(outPath);
        if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
        File.WriteAllBytes(outPath, data);
    }

    private static GfException EntryNotFound(string entry) => new("rpf.entry_not_found", $"{entry} is not in the archive");

    // ---------------------------------------------------------------- rpf.replace

    public static JsonNode Replace(Session s, Params p)
    {
        var path = p.FilePath("path");
        var entryPath = p.String("entry");
        var file = p.FilePath("file");
        var outPath = p.OptFilePath("out");
        var target = outPath ?? path;
        s.EnsureWritable(target);

        if (!File.Exists(path)) throw Errors.NotFound(path);
        if (!File.Exists(file)) throw Errors.NotFound(file);
        var segs = Archive.SplitEntryPath(entryPath);
        if (segs.Length == 0) throw Errors.BadParams("'entry' is empty");
        var data = File.ReadAllBytes(file);

        // Validate the source before copying so a bad archive does not leave a half-made 'out'.
        if (Archive.ReadHeader(path) is null) throw new GfException("rpf.bad_header", $"{path} is not an RPF7 archive");

        string? nameForKeys = null;
        if (outPath is not null && !string.Equals(Path.GetFullPath(outPath), Path.GetFullPath(path), StringComparison.OrdinalIgnoreCase))
        {
            var dir = Path.GetDirectoryName(outPath);
            if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
            File.Copy(path, outPath, overwrite: true);
            nameForKeys = Path.GetFileName(path); // NG keys depend on the original file name
        }

        var rpf = Archive.Open(s, target, nameForKeys).Rpf;
        var existing = Archive.Resolve(rpf, entryPath);
        if (existing?.Entry is RpfDirectoryEntry) throw new GfException("rpf.entry_is_dir", $"{entryPath} is a directory");

        bool replaced = existing is not null;
        RpfFile owner;
        RpfDirectoryEntry parentDir;
        string name;
        if (existing is not null)
        {
            owner = existing.Owner;
            parentDir = existing.Entry.Parent;
            name = existing.Entry.Name; // keep the stored spelling
            Archive.PrepareForWrite(owner);
        }
        else
        {
            (owner, parentDir) = Archive.EnsureParentDir(rpf, segs, Archive.PrepareForWrite);
            Archive.PrepareForWrite(owner);
            name = segs[^1];
        }

        RpfFile.CreateFile(parentDir, name, data, overwrite: true);

        return new JsonObject
        {
            ["out"] = target,
            ["entry"] = entryPath,
            ["size"] = data.LongLength,
            ["replaced"] = replaced,
            ["encryption"] = Archive.EncryptionName(rpf.Encryption),
        };
    }

    // ---------------------------------------------------------------- rpf.delete

    public static JsonNode Delete(Session s, Params p)
    {
        var path = p.FilePath("path");
        var entryPath = p.String("entry");
        s.EnsureWritable(path);
        if (Archive.SplitEntryPath(entryPath).Length == 0) throw Errors.BadParams("'entry' is empty");

        var rpf = Archive.Open(s, path).Rpf;
        var res = Archive.Resolve(rpf, entryPath) ?? throw EntryNotFound(entryPath);
        if (res.Entry is RpfDirectoryEntry d && (d.Directories.Count > 0 || d.Files.Count > 0))
            throw new GfException("rpf.dir_not_empty", $"{entryPath} is not empty");
        Archive.PrepareForWrite(res.Owner);
        RpfFile.DeleteEntry(res.Entry);
        return new JsonObject { ["deleted"] = true, ["encryption"] = Archive.EncryptionName(rpf.Encryption) };
    }

    // ---------------------------------------------------------------- rpf.create

    public static JsonNode Create(Session s, Params p)
    {
        var outPath = p.FilePath("out");
        s.EnsureWritable(outPath);
        var encName = (p.OptString("encryption") ?? "open").ToLowerInvariant();
        var enc = encName switch
        {
            "open" => RpfEncryption.OPEN,
            "none" => RpfEncryption.NONE,
            "aes" => RpfEncryption.AES,
            "ng" => throw new GfException("rpf.encryption_unsupported",
                "creating NG-encrypted archives is not supported (CodeWalker only loads the NG decryption tables); use \"open\""),
            _ => throw Errors.BadParams($"unknown encryption '{encName}'"),
        };
        if (enc == RpfEncryption.AES) s.RequireKeys("an AES archive");

        var files = new List<(string Entry, string File)>();
        foreach (var node in p.OptArray("files") ?? new JsonArray())
        {
            if (node is not JsonObject fo) throw Errors.BadParams("'files' items must be objects");
            var fp = new Params(fo);
            var src = fp.FilePath("file");
            if (!File.Exists(src)) throw Errors.NotFound(src);
            var entry = fp.String("entry");
            if (Archive.SplitEntryPath(entry).Length == 0) throw Errors.BadParams("a 'files' entry path is empty");
            files.Add((entry, src));
        }
        var dirs = new List<string>();
        foreach (var node in p.OptArray("dirs") ?? new JsonArray())
        {
            if (node is not JsonValue v || !v.TryGetValue<string>(out var d)) throw Errors.BadParams("'dirs' items must be strings");
            dirs.Add(d);
        }

        var outDir = Path.GetDirectoryName(outPath)!;
        Directory.CreateDirectory(outDir);
        if (File.Exists(outPath)) File.Delete(outPath);

        var rpf = RpfFile.CreateNew(outDir, Path.GetFileName(outPath), enc); // relative relpath, see Archive.Open
        foreach (var d in dirs)
        {
            var segs = Archive.SplitEntryPath(d);
            if (segs.Length == 0) continue;
            // EnsureParentDir creates all but the last segment; add a dummy leaf so every segment is created.
            Archive.EnsureParentDir(rpf, segs.Append("\0").ToArray(), Archive.PrepareForWrite);
        }
        foreach (var (entry, src) in files)
        {
            var segs = Archive.SplitEntryPath(entry);
            var (_, dir) = Archive.EnsureParentDir(rpf, segs, Archive.PrepareForWrite);
            RpfFile.CreateFile(dir, segs[^1], File.ReadAllBytes(src), overwrite: true);
        }

        return new JsonObject
        {
            ["out"] = outPath,
            ["entry_count"] = files.Count,
            ["size"] = new FileInfo(outPath).Length,
        };
    }

    // ---------------------------------------------------------------- rpf.validate

    public static JsonNode Validate(Session s, Params p)
    {
        var path = p.FilePath("path");
        bool deep = p.Bool("deep", true);
        if (!File.Exists(path)) throw Errors.NotFound(path);

        var problems = new JsonArray();
        void Problem(string entry, string code, string message) =>
            problems.Add(new JsonObject { ["entry"] = entry, ["code"] = code, ["message"] = message });

        var hdr = Archive.ReadHeader(path);
        if (hdr is null)
        {
            Problem("", "rpf.bad_header", "not an RPF7 archive (bad magic or file too short)");
            return ValidateResult(false, null, 0, 0, problems);
        }

        Archive.Opened opened;
        try
        {
            opened = Archive.Open(s, path);
        }
        catch (GfException ex) when (ex.Code is "rpf.bad_header")
        {
            Problem("", "rpf.bad_header", ex.Message);
            return ValidateResult(false, Archive.EncryptionName(hdr.Value.Encryption), 0, 0, problems);
        }

        var rpf = opened.Rpf;
        long fileLen = new FileInfo(path).Length;
        int entryCount = 0, checkedCount = 0;

        void Check(RpfFile archive, RpfDirectoryEntry dir, string prefix)
        {
            foreach (var e in ChildrenInOrder(archive, dir))
            {
                entryCount++;
                var ep = prefix + e.Name;
                switch (e)
                {
                    case RpfDirectoryEntry d:
                        Check(archive, d, ep + "/");
                        break;
                    case RpfFileEntry f:
                        long start = archive.StartPos + (long)f.FileOffset * 512;
                        if (start + f.GetFileSize() > fileLen)
                        {
                            Problem(ep, "rpf.entry_unreadable", "entry data lies beyond the end of the file");
                            break;
                        }
                        if (f is RpfBinaryFileEntry b && b.NameLower.EndsWith(".rpf"))
                        {
                            var child = archive.FindChildArchive(b);
                            if (child?.Root is null)
                            {
                                Problem(ep, "rpf.bad_header", "nested archive could not be read" + (s.KeysLoaded ? "" : " (encrypted? call init)"));
                                break;
                            }
                            Check(child, child.Root, ep + "/");
                            break;
                        }
                        if (!deep) break;
                        checkedCount++;
                        try
                        {
                            CheckFile(f, s);
                        }
                        catch (GfException ex) when (ex.Code == "keys.missing")
                        {
                            Problem(ep, "keys.missing", ex.Message);
                        }
                        catch (Exception ex)
                        {
                            Problem(ep, "rpf.entry_unreadable", Errors.Map(ex).Message);
                        }
                        break;
                }
            }
        }

        Check(rpf, rpf.Root, "");
        foreach (var w in opened.Warnings) Problem("", "rpf.entry_unreadable", w);
        return ValidateResult(problems.Count == 0, Archive.EncryptionName(rpf.Encryption), entryCount, checkedCount, problems);
    }

    private static void CheckFile(RpfFileEntry f, Session s)
    {
        switch (f)
        {
            case RpfBinaryFileEntry b:
            {
                var data = Archive.ReadBinary(b, s);
                if (data.LongLength != b.FileUncompressedSize && b.GetFileSize() != 0)
                    throw new GfException("rpf.entry_unreadable", $"size {data.LongLength} does not match the table of contents ({b.FileUncompressedSize})");
                break;
            }
            case RpfResourceFileEntry r:
            {
                var raw = Archive.ReadResourceRaw(r, s);
                byte[] body;
                try
                {
                    using var ds = new DeflateStream(new MemoryStream(raw, 16, raw.Length - 16), CompressionMode.Decompress);
                    using var ms = new MemoryStream();
                    ds.CopyTo(ms);
                    body = ms.ToArray();
                }
                catch (Exception ex)
                {
                    throw new GfException("rpf.entry_unreadable", "resource data does not decompress: " + ex.Message);
                }
                long expected = (long)r.SystemSize + r.GraphicsSize;
                if (body.LongLength != expected)
                    throw new GfException("rpf.entry_unreadable", $"resource decompresses to {body.LongLength} bytes, header says {expected}");
                break;
            }
        }
    }

    private static JsonObject ValidateResult(bool ok, string? encryption, int entryCount, int checkedCount, JsonArray problems) => new()
    {
        ["ok"] = ok,
        ["encryption"] = encryption,
        ["entry_count"] = entryCount,
        ["checked"] = checkedCount,
        ["problems"] = problems,
    };
}
