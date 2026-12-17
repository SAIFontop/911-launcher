using System.Security.Cryptography;
using System.Text.Json.Nodes;
using Xunit;

namespace GtaFormats.Tests;

/// <summary>RPF7 round trip on archives built in a temp folder (open encryption, no keys needed).</summary>
public class RpfTests
{
    private static byte[] Random(int n, int seed)
    {
        var r = new Random(seed);
        var b = new byte[n];
        r.NextBytes(b);
        return b;
    }

    private sealed class Fixture : IDisposable
    {
        public TempDir Dir = new();
        public Sidecar Sc = new("--idle", "0");
        public byte[] RootTxt = "hello from the root\r\n"u8.ToArray();
        public byte[] Nested = Random(70_000, 1);           // compressible? no - random: stored compressed anyway
        public byte[] InnerTxt = "inside the inner archive"u8.ToArray();
        public string Inner = "", Outer = "";

        public Fixture()
        {
            var innerSrc = Dir.Write("src/inner.txt", InnerTxt);
            Inner = Dir.File("inner.rpf");
            var r1 = Sc.Call("rpf.create", J.O(("out", Inner), ("files", J.A(J.O(("entry", "inner.txt"), ("file", innerSrc))))));
            Assert.Equal(1, r1["entry_count"]!.GetValue<int>());

            var rootSrc = Dir.Write("src/root.txt", RootTxt);
            var nestedSrc = Dir.Write("src/nested.dat", Nested);
            Outer = Dir.File("out/outer.rpf");
            var r2 = Sc.Call("rpf.create", J.O(
                ("out", Outer),
                ("encryption", "open"),
                ("files", J.A(
                    J.O(("entry", "root.txt"), ("file", rootSrc)),
                    J.O(("entry", "data/sub/nested.dat"), ("file", nestedSrc)),
                    J.O(("entry", "packs/inner.rpf"), ("file", Inner)))),
                ("dirs", J.A("empty/dir"))));
            Assert.Equal(3, r2["entry_count"]!.GetValue<int>());
            Assert.Equal(new FileInfo(Outer).Length, r2["size"]!.GetValue<long>());
        }

        public byte[] Extract(string archive, string entry)
        {
            var o = Dir.File("x/" + Guid.NewGuid().ToString("N"));
            var r = Sc.Call("rpf.extract", J.O(("path", archive), ("entry", entry), ("out", o)));
            Assert.Equal(o, r["out"]!.GetValue<string>());
            var data = File.ReadAllBytes(o);
            Assert.Equal(data.LongLength, r["size"]!.GetValue<long>());
            return data;
        }

        public void Dispose() { Sc.Dispose(); Dir.Dispose(); }
    }

    [Fact]
    public void Create_List_Extract_RoundTrip()
    {
        using var f = new Fixture();
        var list = f.Sc.Call("rpf.list", J.O(("path", f.Outer)));
        Assert.Equal("open", list["encryption"]!.GetValue<string>());
        var paths = J.Entries(list).Select(e => e["path"]!.GetValue<string>()).ToList();
        Assert.Equal(paths.Count, list["entry_count"]!.GetValue<int>());
        foreach (var expected in new[] { "root.txt", "data", "data/sub", "data/sub/nested.dat", "packs", "packs/inner.rpf", "packs/inner.rpf/inner.txt", "empty", "empty/dir" })
            Assert.Contains(expected, paths);

        Assert.Equal("dir", J.Entry(list, "empty/dir")!["kind"]!.GetValue<string>());
        var inner = J.Entry(list, "packs/inner.rpf")!;
        Assert.Equal("rpf", inner["kind"]!.GetValue<string>());
        Assert.Equal("open", inner["encryption"]!.GetValue<string>());
        var nested = J.Entry(list, "data/sub/nested.dat")!;
        Assert.Equal("file", nested["kind"]!.GetValue<string>());
        Assert.Equal(f.Nested.Length, nested["size"]!.GetValue<long>());
        Assert.True(nested["compressed"]!.GetValue<bool>());
        Assert.False(nested["encrypted"]!.GetValue<bool>());
        // depth-first: a directory comes before its children
        Assert.True(paths.IndexOf("data") < paths.IndexOf("data/sub/nested.dat"));
        Assert.True(paths.IndexOf("packs/inner.rpf") < paths.IndexOf("packs/inner.rpf/inner.txt"));

        // non-recursive does not enter nested archives
        var flat = f.Sc.Call("rpf.list", J.O(("path", f.Outer), ("recursive", false)));
        Assert.Null(J.Entry(flat, "packs/inner.rpf/inner.txt"));
        Assert.NotNull(J.Entry(flat, "packs/inner.rpf"));

        Assert.Equal(f.RootTxt, f.Extract(f.Outer, "root.txt"));
        Assert.Equal(f.RootTxt, f.Extract(f.Outer, "ROOT.TXT")); // case-insensitive
        Assert.Equal(f.Nested, f.Extract(f.Outer, "data/sub/nested.dat"));
        Assert.Equal(f.InnerTxt, f.Extract(f.Outer, "packs/inner.rpf/inner.txt"));
        Assert.Equal(File.ReadAllBytes(f.Inner), f.Extract(f.Outer, "packs/inner.rpf"));

        Assert.Equal("rpf.entry_not_found", f.Sc.Fail("rpf.extract", J.O(("path", f.Outer), ("entry", "nope.txt"), ("out", f.Dir.File("n")))));
        Assert.Equal("rpf.entry_is_dir", f.Sc.Fail("rpf.extract", J.O(("path", f.Outer), ("entry", "data/sub"), ("out", f.Dir.File("n")))));
        Assert.Equal("io.not_found", f.Sc.Fail("rpf.list", J.O(("path", f.Dir.File("missing.rpf")))));
        var notRpf = f.Dir.Write("plain.rpf", "not an archive at all");
        Assert.Equal("rpf.bad_header", f.Sc.Fail("rpf.list", J.O(("path", notRpf))));
    }

    [Fact]
    public void Replace_WithOut_LeavesOriginalUnchanged()
    {
        using var f = new Fixture();
        var before = SHA256.HashData(File.ReadAllBytes(f.Outer));
        var newData = "replaced content, longer than before? no - shorter"u8.ToArray();
        var newSrc = f.Dir.Write("src/new.dat", newData);
        var copy = f.Dir.File("mods/outer.rpf");

        var r = f.Sc.Call("rpf.replace", J.O(("path", f.Outer), ("entry", "data/sub/nested.dat"), ("file", newSrc), ("out", copy)));
        Assert.True(r["replaced"]!.GetValue<bool>());
        Assert.Equal(copy, r["out"]!.GetValue<string>());
        Assert.Equal(newData.Length, r["size"]!.GetValue<long>());

        Assert.Equal(before, SHA256.HashData(File.ReadAllBytes(f.Outer)));
        Assert.Equal(f.Nested, f.Extract(f.Outer, "data/sub/nested.dat"));
        Assert.Equal(newData, f.Extract(copy, "data/sub/nested.dat"));
        Assert.Equal(f.RootTxt, f.Extract(copy, "root.txt"));

        // add a new entry (with a new directory) inside the nested archive of the copy, in place
        var added = Random(5000, 2);
        var addedSrc = f.Dir.Write("src/added.bin", added);
        var r2 = f.Sc.Call("rpf.replace", J.O(("path", copy), ("entry", "packs/inner.rpf/added/new.bin"), ("file", addedSrc)));
        Assert.False(r2["replaced"]!.GetValue<bool>());
        Assert.Equal(added, f.Extract(copy, "packs/inner.rpf/added/new.bin"));
        Assert.Equal(f.InnerTxt, f.Extract(copy, "packs/inner.rpf/inner.txt"));
        var list = f.Sc.Call("rpf.list", J.O(("path", copy)));
        Assert.Equal("dir", J.Entry(list, "packs/inner.rpf/added")!["kind"]!.GetValue<string>());

        // a bigger replacement forces data to move; everything must stay readable
        var big = Random(300_000, 3);
        var bigSrc = f.Dir.Write("src/big.bin", big);
        f.Sc.Call("rpf.replace", J.O(("path", copy), ("entry", "root.txt"), ("file", bigSrc)));
        Assert.Equal(big, f.Extract(copy, "root.txt"));
        Assert.Equal(added, f.Extract(copy, "packs/inner.rpf/added/new.bin"));
        Assert.Equal(newData, f.Extract(copy, "data/sub/nested.dat"));

        var v = f.Sc.Call("rpf.validate", J.O(("path", copy)));
        Assert.True(v["ok"]!.GetValue<bool>(), v.ToJsonString());
    }

    [Fact]
    public void Delete_FilesAndDirs()
    {
        using var f = new Fixture();
        Assert.True(f.Sc.Call("rpf.delete", J.O(("path", f.Outer), ("entry", "root.txt")))["deleted"]!.GetValue<bool>());
        Assert.Equal("rpf.entry_not_found", f.Sc.Fail("rpf.extract", J.O(("path", f.Outer), ("entry", "root.txt"), ("out", f.Dir.File("n")))));
        Assert.Equal("rpf.dir_not_empty", f.Sc.Fail("rpf.delete", J.O(("path", f.Outer), ("entry", "data"))));
        Assert.Equal("rpf.entry_not_found", f.Sc.Fail("rpf.delete", J.O(("path", f.Outer), ("entry", "nope"))));
        f.Sc.Call("rpf.delete", J.O(("path", f.Outer), ("entry", "empty/dir")));
        f.Sc.Call("rpf.delete", J.O(("path", f.Outer), ("entry", "packs/inner.rpf/inner.txt")));

        var list = f.Sc.Call("rpf.list", J.O(("path", f.Outer)));
        Assert.Null(J.Entry(list, "root.txt"));
        Assert.Null(J.Entry(list, "empty/dir"));
        Assert.NotNull(J.Entry(list, "empty"));
        Assert.Null(J.Entry(list, "packs/inner.rpf/inner.txt"));
        Assert.Equal(f.Nested, f.Extract(f.Outer, "data/sub/nested.dat"));

        var v = f.Sc.Call("rpf.validate", J.O(("path", f.Outer)));
        Assert.True(v["ok"]!.GetValue<bool>(), v.ToJsonString());
    }

    [Fact]
    public void Validate_OkAndCorrupted()
    {
        using var f = new Fixture();
        var v = f.Sc.Call("rpf.validate", J.O(("path", f.Outer)));
        Assert.True(v["ok"]!.GetValue<bool>(), v.ToJsonString());
        Assert.Equal("open", v["encryption"]!.GetValue<string>());
        Assert.Equal(3, v["checked"]!.GetValue<int>()); // root.txt, nested.dat, inner.rpf/inner.txt
        Assert.Equal(9, v["entry_count"]!.GetValue<int>());
        Assert.Empty(v["problems"]!.AsArray());

        var shallow = f.Sc.Call("rpf.validate", J.O(("path", f.Outer), ("deep", false)));
        Assert.True(shallow["ok"]!.GetValue<bool>());
        Assert.Equal(0, shallow["checked"]!.GetValue<int>());

        // corrupt the header magic of a copy
        var bad = f.Dir.File("bad.rpf");
        var bytes = File.ReadAllBytes(f.Outer);
        bytes[0] = 0; bytes[1] = 0; bytes[2] = 0; bytes[3] = 0;
        File.WriteAllBytes(bad, bytes);
        var vb = f.Sc.Call("rpf.validate", J.O(("path", bad)));
        Assert.False(vb["ok"]!.GetValue<bool>());
        var problems = vb["problems"]!.AsArray();
        Assert.Single(problems);
        Assert.Equal("rpf.bad_header", problems[0]!["code"]!.GetValue<string>());
        Assert.Equal("", problems[0]!["entry"]!.GetValue<string>());

        // corrupt one file's compressed data (not the header): deep validate reports that entry
        var bad2 = f.Dir.File("bad2.rpf");
        var b2 = File.ReadAllBytes(f.Outer);
        // the table of contents fits in the first 512-byte block; scramble everything after it
        for (int i = 512; i < b2.Length; i++) b2[i] ^= 0x5A;
        File.WriteAllBytes(bad2, b2);
        var vb2 = f.Sc.Call("rpf.validate", J.O(("path", bad2)));
        Assert.False(vb2["ok"]!.GetValue<bool>());

        Assert.Equal("io.not_found", f.Sc.Fail("rpf.validate", J.O(("path", f.Dir.File("missing.rpf")))));
    }

    [Fact]
    public void Create_Overwrites_And_RejectsNg()
    {
        using var f = new Fixture();
        var src = f.Dir.Write("src/a.txt", "a");
        var r = f.Sc.Call("rpf.create", J.O(("out", f.Outer), ("files", J.A(J.O(("entry", "a.txt"), ("file", src))))));
        Assert.Equal(1, r["entry_count"]!.GetValue<int>());
        var list = f.Sc.Call("rpf.list", J.O(("path", f.Outer)));
        Assert.Single(J.Entries(list));
        Assert.Equal("rpf.encryption_unsupported", f.Sc.Fail("rpf.create", J.O(("out", f.Dir.File("ng.rpf")), ("encryption", "ng"))));
        Assert.Equal("keys.missing", f.Sc.Fail("rpf.create", J.O(("out", f.Dir.File("aes.rpf")), ("encryption", "aes"))));
        Assert.Equal("io.not_found", f.Sc.Fail("rpf.create", J.O(("out", f.Dir.File("m.rpf")), ("files", J.A(J.O(("entry", "x"), ("file", f.Dir.File("missing"))))))));
    }

    [Fact]
    public void WriteGuard_RefusesWritesIntoGtaFolder_EvenWhenInitFails()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar("--keys-cache", dir.File("keys"));
        var fakeGta = Path.Combine(dir.Path, "Fake GTA");
        Directory.CreateDirectory(fakeGta);
        var dummyExe = new byte[4096];
        dummyExe[0] = (byte)'M'; dummyExe[1] = (byte)'Z';
        File.WriteAllBytes(Path.Combine(fakeGta, "GTA5.exe"), dummyExe);

        Assert.Equal("keys.load_failed", sc.Fail("init", J.O(("gta_path", fakeGta))));
        Assert.False(sc.Call("ping")["keys_loaded"]!.GetValue<bool>());

        var src = dir.Write("a.txt", "a");
        var target = Path.Combine(fakeGta, "mods", "x.rpf");
        Assert.Equal("rpf.write_refused", sc.Fail("rpf.create", J.O(("out", target), ("files", J.A(J.O(("entry", "a.txt"), ("file", src)))))));
        // different spelling of the same folder is still refused
        Assert.Equal("rpf.write_refused", sc.Fail("rpf.create", J.O(("out", Path.Combine(fakeGta.ToUpperInvariant(), ".", "y.rpf")))));
        Assert.False(File.Exists(target));
        Assert.False(Directory.Exists(Path.Combine(fakeGta, "mods")));

        // an archive outside may be read, but not extracted/replaced into the GTA folder
        var outside = dir.File("ok.rpf");
        sc.Call("rpf.create", J.O(("out", outside), ("files", J.A(J.O(("entry", "a.txt"), ("file", src))))));
        Assert.Equal("rpf.write_refused", sc.Fail("rpf.extract", J.O(("path", outside), ("entry", "a.txt"), ("out", Path.Combine(fakeGta, "a.txt")))));
        Assert.Equal("rpf.write_refused", sc.Fail("rpf.replace", J.O(("path", outside), ("entry", "a.txt"), ("file", src), ("out", Path.Combine(fakeGta, "c.rpf")))));
        Assert.Equal("rpf.write_refused", sc.Fail("meta.from_xml", J.O(("xml", "<CMapData/>"), ("out", Path.Combine(fakeGta, "x.ymap")))));
        // a sibling folder whose name only starts with the GTA folder name is fine
        var sibling = fakeGta + " Mods";
        sc.Call("rpf.create", J.O(("out", Path.Combine(sibling, "z.rpf"))));
        Assert.True(File.Exists(Path.Combine(sibling, "z.rpf")));
        Assert.Equal(new[] { "GTA5.exe" }, Directory.GetFileSystemEntries(fakeGta).Select(Path.GetFileName).ToArray());
    }

    [Fact]
    public void Init_MissingExe_IsNotFound()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar();
        Assert.Equal("io.not_found", sc.Fail("init", J.O(("gta_path", dir.Path))));
    }
}
