using System.IO.Compression;
using System.Text.Json.Nodes;
using System.Xml;

namespace GtaFormats;

/// <summary>
/// Reads an OpenIV package (.oiv = zip with assembly.xml + content/). Nothing is installed.
/// Format notes (OpenIV package v2.x, from public packages; see README for what is a guess):
/// <code>
/// &lt;package version="2.2" id="{guid}" target="Five"&gt;
///   &lt;metadata&gt; name, version{major,minor,tag}, author{displayName,…}, description, largeDescription, licence &lt;/metadata&gt;
///   &lt;content&gt;
///     &lt;add source="x.asi"&gt;x.asi&lt;/add&gt;                             (loose file in the game folder)
///     &lt;archive path="update\update.rpf" createIfNotExist="True" type="RPF7"&gt;
///       &lt;add source="visualsettings.dat"&gt;common\data\visualsettings.dat&lt;/add&gt;
///       &lt;delete&gt;common\data\old.meta&lt;/delete&gt;
///       &lt;xml path="common\data\dlclist.xml"&gt; &lt;add xpath="…"&gt;…&lt;/add&gt; &lt;/xml&gt;
///       &lt;archive path="x64\dlcpacks\foo\dlc.rpf" …&gt; … &lt;/archive&gt;
///     &lt;/archive&gt;
///   &lt;/content&gt;
/// &lt;/package&gt;
/// </code>
/// <c>source</c> paths are relative to the package's <c>content/</c> folder; <c>package_path</c> gives the
/// zip entry actually found.
/// </summary>
internal static class OivOps
{
    public static JsonNode Read(Params p)
    {
        var file = p.FilePath("file");
        if (!File.Exists(file)) throw Errors.NotFound(file);

        ZipArchive zip;
        try { zip = ZipFile.OpenRead(file); }
        catch (InvalidDataException ex) { throw new GfException("oiv.not_a_package", $"{file} is not a zip package: {ex.Message}"); }

        using (zip)
        {
            var names = zip.Entries
                .Where(e => !(e.FullName.EndsWith('/') || e.FullName.EndsWith('\\')))
                .Select(e => e.FullName.Replace('\\', '/'))
                .ToList();
            var byLower = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (var n in names) byLower.TryAdd(n, n);

            var asmEntry = zip.Entries.FirstOrDefault(e => string.Equals(e.FullName.Replace('\\', '/'), "assembly.xml", StringComparison.OrdinalIgnoreCase))
                ?? throw new GfException("oiv.no_assembly", "assembly.xml is missing from the package root");
            string asmXml;
            using (var r = new StreamReader(asmEntry.Open(), detectEncodingFromByteOrderMarks: true))
                asmXml = r.ReadToEnd();

            var doc = new XmlDocument { XmlResolver = null };
            try
            {
                using var sr = new StringReader(asmXml);
                using var xr = XmlReader.Create(sr, new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null });
                doc.Load(xr);
            }
            catch (XmlException ex) { throw new GfException("oiv.bad_assembly", "assembly.xml is not valid XML: " + ex.Message); }

            var pkg = doc.DocumentElement;
            if (pkg is null || !Eq(pkg.LocalName, "package"))
                throw new GfException("oiv.bad_assembly", "assembly.xml has no <package> root element");

            var meta = Child(pkg, "metadata");
            var metadata = new JsonObject
            {
                ["name"] = Text(Child(meta, "name")),
                ["version"] = VersionText(Child(meta, "version")),
                ["author"] = Text(Child(Child(meta, "author"), "displayName")) ?? Text(Child(meta, "author")),
                ["description"] = Text(Child(meta, "description")),
                ["large_description"] = Text(Child(meta, "largeDescription")),
                ["license"] = Text(Child(meta, "licence") ?? Child(meta, "license")),
            };

            var archives = new JsonArray();
            var loose = new JsonArray();
            var content = Child(pkg, "content");
            if (content is not null)
            {
                foreach (var el in Elements(content))
                {
                    if (Eq(el.LocalName, "archive")) archives.Add(ReadArchive(el, byLower));
                    else loose.Add(ReadOp(el, byLower));
                }
            }

            return new JsonObject
            {
                ["assembly_version"] = pkg.GetAttribute("version") is { Length: > 0 } v ? v : null,
                ["target"] = pkg.GetAttribute("target") is { Length: > 0 } t ? t : null,
                ["metadata"] = metadata,
                ["archives"] = archives,
                ["loose"] = loose,
                ["files"] = new JsonArray(names.Select(n => (JsonNode?)n).ToArray()),
                ["assembly_xml"] = asmXml,
            };
        }
    }

    private static JsonObject ReadArchive(XmlElement el, Dictionary<string, string> files)
    {
        var ops = new JsonArray();
        var nested = new JsonArray();
        foreach (var c in Elements(el))
        {
            if (Eq(c.LocalName, "archive")) nested.Add(ReadArchive(c, files));
            else ops.Add(ReadOp(c, files));
        }
        return new JsonObject
        {
            ["path"] = Slash(el.GetAttribute("path")),
            ["create_if_not_exist"] = bool.TryParse(el.GetAttribute("createIfNotExist"), out var b) && b,
            ["type"] = el.GetAttribute("type") is { Length: > 0 } t ? t : null,
            ["ops"] = ops,
            ["archives"] = nested,
        };
    }

    private static JsonObject ReadOp(XmlElement el, Dictionary<string, string> files)
    {
        var name = el.LocalName;
        if (Eq(name, "add"))
        {
            var source = Slash(el.GetAttribute("source"));
            return new JsonObject
            {
                ["op"] = "add",
                ["source"] = source,
                ["target"] = Slash(el.InnerText.Trim()),
                ["package_path"] = FindInPackage(source, files),
            };
        }
        if (Eq(name, "delete"))
            return new JsonObject { ["op"] = "delete", ["target"] = Slash(el.InnerText.Trim()) };
        if (Eq(name, "xml"))
            return new JsonObject { ["op"] = "xml", ["target"] = Slash(el.GetAttribute("path")), ["xml"] = el.InnerXml };
        // Anything else (text edits, fonts, …) is passed through for the installer to decide.
        return new JsonObject
        {
            ["op"] = name,
            ["target"] = Slash(el.HasAttribute("path") ? el.GetAttribute("path") : el.InnerText.Trim()),
            ["xml"] = el.OuterXml,
        };
    }

    private static string? FindInPackage(string source, Dictionary<string, string> files)
    {
        if (string.IsNullOrEmpty(source)) return null;
        var s = source.TrimStart('/');
        if (files.TryGetValue("content/" + s, out var hit)) return hit;
        if (files.TryGetValue(s, out hit)) return hit;
        return null;
    }

    private static string? VersionText(XmlElement? v)
    {
        if (v is null) return null;
        var major = Text(Child(v, "major"));
        var minor = Text(Child(v, "minor"));
        var tag = Text(Child(v, "tag"));
        if (major is null && minor is null) return Text(v);
        var s = (major ?? "0") + "." + (minor ?? "0");
        return string.IsNullOrEmpty(tag) ? s : s + " " + tag;
    }

    private static IEnumerable<XmlElement> Elements(XmlNode n) => n.ChildNodes.OfType<XmlElement>();

    private static XmlElement? Child(XmlNode? n, string name) =>
        n is null ? null : Elements(n).FirstOrDefault(e => Eq(e.LocalName, name));

    private static string? Text(XmlNode? n)
    {
        if (n is null) return null;
        var t = n.InnerText.Trim();
        return t.Length == 0 ? null : t;
    }

    private static string Slash(string s) => s.Replace('\\', '/');

    private static bool Eq(string a, string b) => string.Equals(a, b, StringComparison.OrdinalIgnoreCase);
}
