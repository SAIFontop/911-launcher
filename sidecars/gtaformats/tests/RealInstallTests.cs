using System.Diagnostics;
using System.Text.Json.Nodes;
using Xunit;
using Xunit.Abstractions;

namespace GtaFormats.Tests;

/// <summary>
/// real-install, read-only: these run only when GTA V Legacy is installed at the default path.
/// Nothing is ever written into the GTA folder (all outputs and the keys cache go to temp dirs;
/// the sidecar's write guard would refuse it anyway).
/// </summary>
public class RealInstallTests
{
    private const string Gta = RealInstallFactAttribute.GtaPath;
    private static string UpdateRpf => Path.Combine(Gta, "update", "update.rpf");
    // A copy of the real visualsettings.dat, for inspection (outside the repo).
    private static readonly string ScratchCopy = Path.Combine(Path.GetTempPath(), "gtaformats-tests", "visualsettings.dat");

    private readonly ITestOutputHelper _out;
    public RealInstallTests(ITestOutputHelper output) { _out = output; }

    private static readonly string KeysCache = Path.Combine(Path.GetTempPath(), "gtaformats-tests", "keys-cache");

    [RealInstallFact]
    public void Init_List_Extract_VisualSettings()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar("--keys-cache", KeysCache);

        var sw = Stopwatch.StartNew();
        var init = sc.Call("init", J.O(("gta_path", Gta)));
        var initMs = sw.ElapsedMilliseconds;
        Assert.True(init["keys_loaded"]!.GetValue<bool>());
        _out.WriteLine($"init: {initMs} ms wall, elapsed_ms={init["elapsed_ms"]}, from_cache={init["from_cache"]}");

        sw.Restart();
        var list = sc.Call("rpf.list", J.O(("path", UpdateRpf)), timeoutSeconds: 300);
        var listMs = sw.ElapsedMilliseconds;
        int count = list["entry_count"]!.GetValue<int>();
        _out.WriteLine($"rpf.list update.rpf: {listMs} ms, {count} entries, encryption={list["encryption"]}, warnings={(list["warnings"] as JsonArray)?.Count ?? 0}");
        Assert.Equal("ng", list["encryption"]!.GetValue<string>());
        var vs = J.Entry(list, "common/data/visualsettings.dat");
        Assert.NotNull(vs);
        Assert.Equal("file", vs!["kind"]!.GetValue<string>());

        var outFile = dir.File("visualsettings.dat");
        sw.Restart();
        var ex = sc.Call("rpf.extract", J.O(("path", UpdateRpf), ("entry", "common/data/visualsettings.dat"), ("out", outFile)));
        _out.WriteLine($"rpf.extract visualsettings.dat: {sw.ElapsedMilliseconds} ms, {ex["size"]} bytes");
        var data = File.ReadAllBytes(outFile);
        Assert.Equal(vs["size"]!.GetValue<long>(), data.LongLength);
        var text = System.Text.Encoding.UTF8.GetString(data);
        Assert.Contains("car.", text, StringComparison.OrdinalIgnoreCase); // plain text settings file

        Directory.CreateDirectory(Path.GetDirectoryName(ScratchCopy)!);
        File.Copy(outFile, ScratchCopy, overwrite: true);

        // (the write guard is tested on a fake GTA folder in RpfTests; no write is ever attempted here)

        // header-only validation of the real archive (read-only)
        sw.Restart();
        var v = sc.Call("rpf.validate", J.O(("path", UpdateRpf), ("deep", false)), timeoutSeconds: 300);
        _out.WriteLine($"rpf.validate (shallow) update.rpf: {sw.ElapsedMilliseconds} ms, ok={v["ok"]}, entries={v["entry_count"]}");

        // second process: keys come from the cache
        using var sc2 = new Sidecar("--keys-cache", KeysCache);
        sw.Restart();
        var init2 = sc2.Call("init", J.O(("gta_path", Gta)));
        _out.WriteLine($"init (cached): {sw.ElapsedMilliseconds} ms wall, elapsed_ms={init2["elapsed_ms"]}, from_cache={init2["from_cache"]}");
        Assert.True(init2["from_cache"]!.GetValue<bool>());
        var ex2 = sc2.Call("rpf.extract", J.O(("path", UpdateRpf), ("entry", "common/data/visualsettings.dat"), ("out", dir.File("vs2.dat"))));
        Assert.Equal(data, File.ReadAllBytes(dir.File("vs2.dat")));
    }

    /// <summary>
    /// The FiveM mods use case: copy update.rpf to a temp "mods" folder with a replaced
    /// visualsettings.dat. The original is only read (size and write time are checked afterwards).
    /// </summary>
    [RealInstallFact]
    public void Replace_IntoCopyOfUpdateRpf()
    {
        var before = new FileInfo(UpdateRpf);
        long len = before.Length;
        var mtime = before.LastWriteTimeUtc;

        using var dir = new TempDir();
        using var sc = new Sidecar("--keys-cache", KeysCache);
        sc.Call("init", J.O(("gta_path", Gta)));
        var orig = dir.File("vs_orig.dat");
        sc.Call("rpf.extract", J.O(("path", UpdateRpf), ("entry", "common/data/visualsettings.dat"), ("out", orig)));
        var modified = File.ReadAllText(orig) + "\n# gtaformats test edit\n";
        var src = dir.Write("vs_new.dat", modified);

        var copy = dir.File("mods/update/update.rpf");
        var sw = Stopwatch.StartNew();
        var r = sc.Call("rpf.replace", J.O(("path", UpdateRpf), ("entry", "common/data/visualsettings.dat"), ("file", src), ("out", copy)), timeoutSeconds: 600);
        _out.WriteLine($"rpf.replace (copy {len / 1048576} MB + edit): {sw.ElapsedMilliseconds} ms, encryption after={r["encryption"]}");
        Assert.True(r["replaced"]!.GetValue<bool>());
        Assert.Equal("open", r["encryption"]!.GetValue<string>()); // NG root switched to OPEN, as CodeWalker/OpenIV do

        var back = dir.File("vs_back.dat");
        sc.Call("rpf.extract", J.O(("path", copy), ("entry", "common/data/visualsettings.dat"), ("out", back)));
        Assert.Equal(modified, File.ReadAllText(back));

        var l1 = sc.Call("rpf.list", J.O(("path", copy)), timeoutSeconds: 300);
        var l0 = sc.Call("rpf.list", J.O(("path", UpdateRpf)), timeoutSeconds: 300);
        Assert.Equal(l0["entry_count"]!.GetValue<int>(), l1["entry_count"]!.GetValue<int>());

        // an entry inside a nested (still NG) archive of the copy is still readable
        var nestedFile = J.Entries(l0)
            .Where(e => e["kind"]!.GetValue<string>() is "file" or "resource")
            .Select(e => e["path"]!.GetValue<string>())
            .First(p => p.Contains(".rpf/", StringComparison.OrdinalIgnoreCase));
        _out.WriteLine("nested entry checked: " + nestedFile);
        sc.Call("rpf.extract", J.O(("path", UpdateRpf), ("entry", nestedFile), ("out", dir.File("n0"))));
        sc.Call("rpf.extract", J.O(("path", copy), ("entry", nestedFile), ("out", dir.File("n1"))));
        Assert.Equal(File.ReadAllBytes(dir.File("n0")), File.ReadAllBytes(dir.File("n1")));

        var after = new FileInfo(UpdateRpf);
        Assert.Equal(len, after.Length);
        Assert.Equal(mtime, after.LastWriteTimeUtc);
    }

    [RealInstallFact]
    public void Ytd_And_Ydr_FromUpdateRpf()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar("--keys-cache", KeysCache);
        sc.Call("init", J.O(("gta_path", Gta)));
        var list = sc.Call("rpf.list", J.O(("path", UpdateRpf)), timeoutSeconds: 300);
        var resources = J.Entries(list).Where(e => e["kind"]!.GetValue<string>() == "resource").ToList();

        // smallest file that is not a near-empty placeholder (some dictionaries in update.rpf are empty)
        JsonObject? Smallest(string ext) => resources
            .Where(e => e["path"]!.GetValue<string>().EndsWith(ext, StringComparison.OrdinalIgnoreCase))
            .Where(e => e["stored_size"]!.GetValue<long>() >= 16 * 1024)
            .OrderBy(e => e["stored_size"]!.GetValue<long>())
            .FirstOrDefault();

        var ytd = Smallest(".ytd");
        if (ytd is not null)
        {
            var entry = ytd["path"]!.GetValue<string>();
            var tl = sc.Call("ytd.list", J.O(("path", UpdateRpf), ("entry", entry)));
            var texs = tl["textures"]!.AsArray();
            _out.WriteLine($"ytd {entry}: {texs.Count} textures");
            Assert.NotEmpty(texs);
            var first = texs.Select(t => t!).FirstOrDefault(t => t["format"]!.GetValue<string>() != "D3DFMT_BC7");
            if (first is not null)
            {
                var png = dir.File("t.png");
                var r = sc.Call("ytd.export", J.O(("path", UpdateRpf), ("entry", entry), ("texture", first["name"]!.GetValue<string>()), ("out", png)));
                var (w, h, _) = AssetTests.DecodePng(File.ReadAllBytes(png));
                Assert.Equal(first["width"]!.GetValue<int>(), w);
                Assert.Equal(first["height"]!.GetValue<int>(), h);
                _out.WriteLine($"  exported {first["name"]} {w}x{h} ({first["format"]})");
            }
            // raw resource extract → loose file → same texture list
            var raw = dir.File("raw.ytd");
            sc.Call("rpf.extract", J.O(("path", UpdateRpf), ("entry", entry), ("out", raw)));
            var tl2 = sc.Call("ytd.list", J.O(("file", raw)));
            Assert.Equal(texs.ToJsonString(), tl2["textures"]!.ToJsonString());
        }
        else _out.WriteLine("no .ytd in update.rpf");

        var ydr = Smallest(".ydr");
        if (ydr is not null)
        {
            var entry = ydr["path"]!.GetValue<string>();
            var glb = dir.File("m.glb");
            var r = sc.Call("ydr.to_gltf", J.O(("path", UpdateRpf), ("entry", entry), ("out", glb)));
            _out.WriteLine($"ydr {entry}: meshes={r["meshes"]} vertices={r["vertices"]} triangles={r["triangles"]}");
            var (json, bin) = GlbCheck.Parse(File.ReadAllBytes(glb));
            GlbCheck.PositionAccessor(json);
        }
        else _out.WriteLine("no .ydr in update.rpf");

        var meta = J.Entries(list).Select(e => e["path"]!.GetValue<string>())
            .FirstOrDefault(p => p.EndsWith(".ymt", StringComparison.OrdinalIgnoreCase) || p.EndsWith(".ymap", StringComparison.OrdinalIgnoreCase));
        if (meta is not null)
        {
            var x = sc.Call("meta.to_xml", J.O(("path", UpdateRpf), ("entry", meta)));
            _out.WriteLine($"meta {meta}: format={x["format"]}, {x["xml"]!.GetValue<string>().Length} chars");
            Assert.StartsWith("<?xml", x["xml"]!.GetValue<string>());
        }
    }
}
