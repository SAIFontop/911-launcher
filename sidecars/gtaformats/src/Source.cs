using CodeWalker.GameFiles;

namespace GtaFormats;

/// <summary>
/// Loads the input of a conversion method: <c>{file}</c> (loose file on disk) or <c>{path, entry}</c>
/// (entry inside an archive). Returns the data in the form CodeWalker loaders expect.
/// </summary>
internal static class Source
{
    public sealed record Loaded(RpfFileEntry Entry, byte[] Data, string Name);

    public static Loaded Load(Session s, Params p)
    {
        var file = p.OptFilePath("file");
        if (file is not null)
        {
            if (!File.Exists(file)) throw Errors.NotFound(file);
            var data = File.ReadAllBytes(file);
            var name = Path.GetFileName(file);
            return new Loaded(CreateFileEntry(name, file, ref data), data, name);
        }

        if (!p.Has("path")) throw Errors.BadParams("either 'file' or 'path' + 'entry' is required");
        var path = p.FilePath("path");
        var entryPath = p.String("entry");
        var rpf = Archive.Open(s, path).Rpf;
        var res = Archive.Resolve(rpf, entryPath) ?? throw new GfException("rpf.entry_not_found", $"{entryPath} is not in the archive");
        if (res.Entry is not RpfFileEntry fe) throw new GfException("rpf.entry_is_dir", $"{entryPath} is a directory");
        return new Loaded(fe, Archive.ReadForLoad(fe, s), fe.Name);
    }

    /// <summary>Same as CodeWalker ExploreForm.CreateFileEntry: a loose file becomes a resource or binary entry.</summary>
    public static RpfFileEntry CreateFileEntry(string name, string path, ref byte[] data)
    {
        RpfFileEntry e;
        uint rsc7 = data.Length > 4 ? BitConverter.ToUInt32(data, 0) : 0;
        if (rsc7 == Archive.Rsc7Magic)
        {
            e = RpfFile.CreateResourceFileEntry(ref data, 0);
            data = ResourceBuilder.Decompress(data);
        }
        else
        {
            var be = new RpfBinaryFileEntry();
            be.FileSize = (uint)data.Length;
            be.FileUncompressedSize = be.FileSize;
            e = be;
        }
        e.Name = name;
        e.NameLower = name.ToLowerInvariant();
        e.NameHash = JenkHash.GenHash(e.NameLower);
        e.ShortNameHash = JenkHash.GenHash(Path.GetFileNameWithoutExtension(e.NameLower));
        e.Path = path;
        return e;
    }
}
