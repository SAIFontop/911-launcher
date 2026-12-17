using System.Text.Json.Nodes;
using System.Xml;
using CodeWalker.GameFiles;

namespace GtaFormats;

internal static class MetaOps
{
    private static bool _stringsLoaded;

    /// <summary>Feeds CodeWalker's strings.txt (if shipped next to the exe) to the hash→name index once.</summary>
    private static void EnsureStrings()
    {
        if (_stringsLoaded) return;
        _stringsLoaded = true;
        try
        {
            var f = Path.Combine(AppContext.BaseDirectory, "strings.txt");
            if (!File.Exists(f)) return;
            foreach (var line in File.ReadLines(f))
            {
                var t = line.Trim();
                if (t.Length > 0) JenkIndex.Ensure(t);
            }
        }
        catch (Exception ex) { Console.Error.WriteLine("gtaformats: strings.txt not loaded: " + ex.Message); }
    }

    // ---------------------------------------------------------------- meta.to_xml

    public static JsonNode ToXml(Session s, Params p)
    {
        EnsureStrings();
        var src = Source.Load(s, p);
        JenkIndex.Ensure(Path.GetFileNameWithoutExtension(src.Name).ToLowerInvariant());

        string xml, xmlName;
        try
        {
            xml = MetaXml.GetXml(src.Entry, src.Data, out xmlName, "");
        }
        catch (Exception ex)
        {
            throw new GfException("meta.convert_failed", $"{src.Name}: {ex.GetType().Name}: {ex.Message}");
        }
        if (string.IsNullOrEmpty(xml))
            throw new GfException("meta.unsupported", $"{src.Name} is not a format CodeWalker converts to XML");

        return new JsonObject
        {
            ["xml"] = xml,
            ["format"] = FormatOf(src.Name, xmlName),
            ["file_name"] = src.Name,
        };
    }

    /// <summary>meta/pso/rbf for META-style files, else the extension CodeWalker handled (ynd, ytd, …).</summary>
    private static string FormatOf(string name, string? xmlName)
    {
        var x = (xmlName ?? "").ToLowerInvariant();
        if (x.EndsWith(".pso.xml")) return "pso";
        if (x.EndsWith(".rbf.xml")) return "rbf";
        var ext = Path.GetExtension(name).TrimStart('.').ToLowerInvariant();
        return ext is "ymt" or "ymap" or "ytyp" or "ymf" ? "meta" : ext;
    }

    // ---------------------------------------------------------------- meta.from_xml

    public static JsonNode FromXml(Session s, Params p)
    {
        var outPath = p.FilePath("out");
        s.EnsureWritable(outPath);
        var xmlFile = p.OptFilePath("xml_file");
        string xmlText;
        if (xmlFile is not null)
        {
            if (!File.Exists(xmlFile)) throw Errors.NotFound(xmlFile);
            xmlText = File.ReadAllText(xmlFile);
        }
        else
        {
            xmlText = p.OptString("xml") ?? throw Errors.BadParams("either 'xml' or 'xml_file' is required");
        }

        // Format: explicit 'format', else the xml_file name (x.ymt.pso.xml), else the output name (x.ymt → x.ymt.xml).
        var outName = Path.GetFileName(outPath);
        var formatParam = p.OptString("format")?.ToLowerInvariant();
        MetaFormat mformat;
        int trim;
        if (formatParam is not null)
        {
            mformat = formatParam switch
            {
                "meta" or "rsc" => MetaFormat.RSC,
                "pso" => MetaFormat.PSO,
                "rbf" => MetaFormat.RBF,
                _ => throw Errors.BadParams($"unknown format '{formatParam}' (meta, pso, rbf)"),
            };
        }
        else if (xmlFile is not null && Path.GetFileName(xmlFile).Count(c => c == '.') >= 2 && xmlFile.EndsWith(".xml", StringComparison.OrdinalIgnoreCase))
        {
            mformat = XmlMeta.GetXMLFormat(Path.GetFileName(xmlFile).ToLowerInvariant(), out trim);
        }
        else
        {
            mformat = XmlMeta.GetXMLFormat(outName.ToLowerInvariant() + ".xml", out trim);
        }
        if (outName.EndsWith(".xml", StringComparison.OrdinalIgnoreCase) || !Path.HasExtension(outName))
            throw new GfException("meta.unsupported", $"cannot tell the binary format from the output name {outName}");

        // Folder with the DDS/asset files referenced by the XML (CodeWalker convention: next to the XML,
        // in a folder named like the file without extensions).
        var assets = p.OptFilePath("assets_dir");
        if (assets is null)
        {
            var baseDir = xmlFile is not null ? Path.GetDirectoryName(xmlFile)! : Path.GetDirectoryName(outPath)!;
            assets = Path.Combine(baseDir, Path.GetFileNameWithoutExtension(outName));
        }

        byte[]? data;
        try
        {
            var doc = new XmlDocument();
            doc.LoadXml(xmlText);
            data = XmlMeta.GetData(doc, mformat, assets);
        }
        catch (XmlException ex)
        {
            throw new GfException("meta.convert_failed", "XML is not well-formed: " + ex.Message);
        }
        catch (Exception ex)
        {
            throw new GfException("meta.convert_failed", $"{XmlMeta.GetXMLFormatName(mformat)}: {ex.GetType().Name}: {ex.Message}");
        }
        if (data is null || data.Length == 0)
            throw new GfException("meta.unsupported", $"{XmlMeta.GetXMLFormatName(mformat)}: schema not supported or document empty");

        RpfOps.WriteFile(outPath, data);
        return new JsonObject { ["out"] = outPath, ["size"] = data.LongLength };
    }
}
