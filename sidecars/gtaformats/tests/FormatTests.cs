using System.Buffers.Binary;
using System.IO.Compression;
using System.Text;
using System.Text.Json.Nodes;
using Xunit;

namespace GtaFormats.Tests;

public class MetaTests
{
    // A tiny CodeWalker-style ymap XML (RSC META). Values are distinctive so they can be found again.
    private const string YmapXml = """
        <?xml version="1.0" encoding="UTF-8"?>
        <CMapData>
          <name>gtaformats_test_map</name>
          <parent />
          <flags value="0" />
          <contentFlags value="1" />
          <streamingExtentsMin x="-150.5" y="-150.5" z="-50" />
          <streamingExtentsMax x="150.5" y="150.5" z="50" />
          <entitiesExtentsMin x="11.25" y="22.5" z="33.75" />
          <entitiesExtentsMax x="12.25" y="23.5" z="34.75" />
          <entities>
            <Item type="CEntityDef">
              <archetypeName>prop_gtaformats_bench</archetypeName>
              <flags value="32" />
              <guid value="123456" />
              <position x="11.75" y="23" z="34.25" />
              <rotation x="0" y="0" z="0" w="1" />
              <scaleXY value="1" />
              <scaleZ value="1" />
              <parentIndex value="-1" />
              <lodDist value="187" />
              <childLodDist value="0" />
              <lodLevel>LODTYPES_DEPTH_ORPHANHD</lodLevel>
              <numChildren value="0" />
              <priorityLevel>PRI_REQUIRED</priorityLevel>
              <extensions />
              <ambientOcclusionMultiplier value="255" />
              <artificialAmbientOcclusion value="255" />
              <tintValue value="0" />
            </Item>
          </entities>
          <containerLods />
          <boxOccluders />
          <occludeModels />
          <physicsDictionaries />
          <instancedData>
            <ImapLink />
            <PropInstanceList />
            <GrassInstanceList />
          </instancedData>
          <timeCycleModifiers />
          <carGenerators />
          <LODLightsSOA>
            <direction />
            <falloff />
            <falloffExponent />
            <timeAndStateFlags />
            <hash />
            <coneInnerAngle />
            <coneOuterAngleOrCapExt />
            <coronaIntensity />
          </LODLightsSOA>
          <DistantLODLightsSOA>
            <position />
            <RGBI />
            <numStreetLights value="0" />
            <category value="0" />
          </DistantLODLightsSOA>
          <block>
            <version value="0" />
            <flags value="0" />
            <name>gtaformats</name>
            <exportedBy>gtaformats-tests</exportedBy>
            <owner />
            <time>17 December 2026 00:00</time>
          </block>
        </CMapData>
        """;

    [Fact]
    public void Ymap_XmlToBinaryToXml_RoundTrip()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar();
        var ymap = dir.File("gtaformats_test_map.ymap");
        var r = sc.Call("meta.from_xml", J.O(("xml", YmapXml), ("out", ymap)));
        Assert.Equal(ymap, r["out"]!.GetValue<string>());
        var bytes = File.ReadAllBytes(ymap);
        Assert.Equal(bytes.LongLength, r["size"]!.GetValue<long>());
        Assert.Equal(0x37435352u, BitConverter.ToUInt32(bytes, 0)); // RSC7 resource

        var x = sc.Call("meta.to_xml", J.O(("file", ymap)));
        Assert.Equal("meta", x["format"]!.GetValue<string>());
        Assert.Equal("gtaformats_test_map.ymap", x["file_name"]!.GetValue<string>());
        var xml = x["xml"]!.GetValue<string>();
        Assert.Contains("<CMapData>", xml);
        Assert.Contains("prop_gtaformats_bench", xml);
        Assert.Contains("gtaformats_test_map", xml);
        Assert.Contains("<position x=\"11.75\" y=\"23\" z=\"34.25\"", xml);
        Assert.Contains("<lodDist value=\"187\"", xml);
        Assert.Contains("<guid value=\"123456\"", xml);
        Assert.Contains("LODTYPES_DEPTH_ORPHANHD", xml);
        Assert.Contains("<entitiesExtentsMin x=\"11.25\" y=\"22.5\" z=\"33.75\"", xml);

        // XML → binary again from the exported XML: same size
        var xmlFile = dir.Write("again/gtaformats_test_map.ymap.xml", xml);
        var again = dir.File("again/gtaformats_test_map.ymap");
        var r2 = sc.Call("meta.from_xml", J.O(("xml_file", xmlFile), ("out", again)));
        Assert.Equal(bytes.LongLength, r2["size"]!.GetValue<long>());

        // the same file inside an archive (path + entry)
        var rpf = dir.File("maps.rpf");
        sc.Call("rpf.create", J.O(("out", rpf), ("files", J.A(J.O(("entry", "stream/gtaformats_test_map.ymap"), ("file", ymap))))));
        var list = sc.Call("rpf.list", J.O(("path", rpf)));
        Assert.Equal("resource", J.Entry(list, "stream/gtaformats_test_map.ymap")!["kind"]!.GetValue<string>());
        var x2 = sc.Call("meta.to_xml", J.O(("path", rpf), ("entry", "stream/gtaformats_test_map.ymap")));
        Assert.Equal(xml, x2["xml"]!.GetValue<string>());

        // a resource extracted raw is byte-identical to what was added
        var extracted = dir.File("extracted.ymap");
        var ex = sc.Call("rpf.extract", J.O(("path", rpf), ("entry", "stream/gtaformats_test_map.ymap"), ("out", extracted)));
        Assert.Equal("resource", ex["kind"]!.GetValue<string>());
        Assert.Equal(bytes, File.ReadAllBytes(extracted));
    }

    [Fact]
    public void Meta_Errors()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar();
        var txt = dir.Write("notes.txt", "hello");
        Assert.Equal("meta.unsupported", sc.Fail("meta.to_xml", J.O(("file", txt))));
        Assert.Equal("meta.convert_failed", sc.Fail("meta.from_xml", J.O(("xml", "<CMapData><unclosed>"), ("out", dir.File("x.ymap")))));
        Assert.Equal("io.not_found", sc.Fail("meta.to_xml", J.O(("file", dir.File("missing.ymt")))));
        Assert.Equal("protocol.bad_params", sc.Fail("meta.from_xml", J.O(("out", dir.File("x.ymap")))));
    }
}

public class OivTests
{
    private const string Assembly = """
        <?xml version="1.0" encoding="UTF-8"?>
        <package version="2.2" id="{4C0A5E3A-0000-4000-8000-000000000001}" target="Five">
          <metadata>
            <name>Test Graphics Mod</name>
            <version>
              <major>1</major>
              <minor>3</minor>
              <tag>Beta</tag>
            </version>
            <author>
              <displayName>Tester</displayName>
              <actionLink>https://example.invalid/</actionLink>
            </author>
            <description><![CDATA[Short description.]]></description>
            <largeDescription displayName="Details"><![CDATA[Long description.]]></largeDescription>
            <licence displayName="License"><![CDATA[Free to use.]]></licence>
          </metadata>
          <content>
            <add source="x.asi">x.asi</add>
            <archive path="update\update.rpf" createIfNotExist="False" type="RPF7">
              <add source="visualsettings.dat">common\data\visualsettings.dat</add>
              <delete>common\data\old.meta</delete>
              <xml path="common\data\dlclist.xml">
                <add xpath="/SMandatoryPacksData/Paths" append="Last">&lt;Item&gt;dlcpacks:/test/&lt;/Item&gt;</add>
              </xml>
              <archive path="x64\dlcpacks\test\dlc.rpf" createIfNotExist="True" type="RPF7">
                <add source="dlc\setup2.xml">setup2.xml</add>
              </archive>
            </archive>
          </content>
        </package>
        """;

    [Fact]
    public void Oiv_Read()
    {
        using var dir = new TempDir();
        var oiv = dir.File("mod.oiv");
        using (var zip = ZipFile.Open(oiv, ZipArchiveMode.Create))
        {
            void Add(string name, string text)
            {
                using var w = new StreamWriter(zip.CreateEntry(name).Open(), new UTF8Encoding(false));
                w.Write(text);
            }
            Add("assembly.xml", Assembly);
            Add("content/visualsettings.dat", "# visualsettings");
            Add("content/x.asi", "MZ");
            Add("content/dlc/setup2.xml", "<SSetupData/>");
        }

        using var sc = new Sidecar();
        var r = sc.Call("oiv.read", J.O(("file", oiv)));
        Assert.Equal("2.2", r["assembly_version"]!.GetValue<string>());
        var m = r["metadata"]!;
        Assert.Equal("Test Graphics Mod", m["name"]!.GetValue<string>());
        Assert.Equal("1.3 Beta", m["version"]!.GetValue<string>());
        Assert.Equal("Tester", m["author"]!.GetValue<string>());
        Assert.Equal("Short description.", m["description"]!.GetValue<string>());
        Assert.Equal("Long description.", m["large_description"]!.GetValue<string>());
        Assert.Equal("Free to use.", m["license"]!.GetValue<string>());

        var arch = r["archives"]!.AsArray().Single()!;
        Assert.Equal("update/update.rpf", arch["path"]!.GetValue<string>());
        Assert.False(arch["create_if_not_exist"]!.GetValue<bool>());
        Assert.Equal("RPF7", arch["type"]!.GetValue<string>());
        var ops = arch["ops"]!.AsArray();
        Assert.Equal(3, ops.Count);
        Assert.Equal("add", ops[0]!["op"]!.GetValue<string>());
        Assert.Equal("visualsettings.dat", ops[0]!["source"]!.GetValue<string>());
        Assert.Equal("common/data/visualsettings.dat", ops[0]!["target"]!.GetValue<string>());
        Assert.Equal("content/visualsettings.dat", ops[0]!["package_path"]!.GetValue<string>());
        Assert.Equal("delete", ops[1]!["op"]!.GetValue<string>());
        Assert.Equal("common/data/old.meta", ops[1]!["target"]!.GetValue<string>());
        Assert.Equal("xml", ops[2]!["op"]!.GetValue<string>());
        Assert.Equal("common/data/dlclist.xml", ops[2]!["target"]!.GetValue<string>());
        Assert.Contains("xpath=\"/SMandatoryPacksData/Paths\"", ops[2]!["xml"]!.GetValue<string>());
        var nested = arch["archives"]!.AsArray().Single()!;
        Assert.Equal("x64/dlcpacks/test/dlc.rpf", nested["path"]!.GetValue<string>());
        Assert.True(nested["create_if_not_exist"]!.GetValue<bool>());
        Assert.Equal("content/dlc/setup2.xml", nested["ops"]![0]!["package_path"]!.GetValue<string>());

        var loose = r["loose"]!.AsArray().Single()!;
        Assert.Equal("x.asi", loose["target"]!.GetValue<string>());
        var files = r["files"]!.AsArray().Select(n => n!.GetValue<string>()).ToList();
        Assert.Contains("assembly.xml", files);
        Assert.Contains("content/dlc/setup2.xml", files);
        Assert.Contains("<package version=\"2.2\"", r["assembly_xml"]!.GetValue<string>());
    }

    [Fact]
    public void Oiv_Errors()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar();
        Assert.Equal("oiv.not_a_package", sc.Fail("oiv.read", J.O(("file", dir.Write("a.oiv", "not a zip")))));
        var noAsm = dir.File("b.oiv");
        using (var zip = ZipFile.Open(noAsm, ZipArchiveMode.Create)) zip.CreateEntry("content/x.txt");
        Assert.Equal("oiv.no_assembly", sc.Fail("oiv.read", J.O(("file", noAsm))));
        var badAsm = dir.File("c.oiv");
        using (var zip = ZipFile.Open(badAsm, ZipArchiveMode.Create))
        using (var w = new StreamWriter(zip.CreateEntry("assembly.xml").Open())) w.Write("<package><unclosed>");
        Assert.Equal("oiv.bad_assembly", sc.Fail("oiv.read", J.O(("file", badAsm))));
    }
}

/// <summary>YTD and YDR built from CodeWalker XML (+ a DDS written here), then read back.</summary>
public class AssetTests
{
    /// <summary>Uncompressed 32-bit A8R8G8B8 DDS (legacy header), one mip. Pixels given as RGBA.</summary>
    internal static byte[] Dds(int w, int h, byte[] rgba)
    {
        var ms = new MemoryStream();
        var bw = new BinaryWriter(ms);
        bw.Write(0x20534444u); // "DDS "
        bw.Write(124u);
        bw.Write(0x1u | 0x2u | 0x4u | 0x8u | 0x1000u); // CAPS|HEIGHT|WIDTH|PITCH|PIXELFORMAT
        bw.Write((uint)h);
        bw.Write((uint)w);
        bw.Write((uint)(w * 4));
        bw.Write(0u); // depth
        bw.Write(1u); // mips
        for (int i = 0; i < 11; i++) bw.Write(0u);
        bw.Write(32u);     // ddspf.size
        bw.Write(0x41u);   // RGB | ALPHAPIXELS
        bw.Write(0u);      // fourcc
        bw.Write(32u);
        bw.Write(0x00FF0000u); bw.Write(0x0000FF00u); bw.Write(0x000000FFu); bw.Write(0xFF000000u);
        bw.Write(0x1000u); // caps: TEXTURE
        bw.Write(0u); bw.Write(0u); bw.Write(0u); bw.Write(0u);
        for (int i = 0; i < w * h; i++) // BGRA in memory
        {
            bw.Write(rgba[i * 4 + 2]); bw.Write(rgba[i * 4 + 1]); bw.Write(rgba[i * 4 + 0]); bw.Write(rgba[i * 4 + 3]);
        }
        bw.Flush();
        return ms.ToArray();
    }

    /// <summary>Decodes the PNGs our encoder writes (RGBA8, filter 0 rows).</summary>
    internal static (int W, int H, byte[] Rgba) DecodePng(byte[] png)
    {
        Assert.Equal(new byte[] { 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A }, png[..8]);
        int pos = 8, w = 0, h = 0;
        var idat = new MemoryStream();
        while (pos < png.Length)
        {
            int len = BinaryPrimitives.ReadInt32BigEndian(png.AsSpan(pos));
            var type = Encoding.ASCII.GetString(png, pos + 4, 4);
            var data = png.AsSpan(pos + 8, len);
            if (type == "IHDR")
            {
                w = BinaryPrimitives.ReadInt32BigEndian(data);
                h = BinaryPrimitives.ReadInt32BigEndian(data[4..]);
                Assert.Equal(8, data[8]);
                Assert.Equal(6, data[9]);
            }
            else if (type == "IDAT") idat.Write(data);
            pos += 12 + len;
        }
        idat.Position = 0;
        using var z = new ZLibStream(idat, CompressionMode.Decompress);
        var raw = new MemoryStream();
        z.CopyTo(raw);
        var rows = raw.ToArray();
        var rgba = new byte[w * h * 4];
        for (int y = 0; y < h; y++)
        {
            Assert.Equal(0, rows[y * (w * 4 + 1)]);
            Buffer.BlockCopy(rows, y * (w * 4 + 1) + 1, rgba, y * w * 4, w * 4);
        }
        return (w, h, rgba);
    }

    [Fact]
    public void Ytd_FromXmlWithDds_List_Export()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar();
        int w = 4, h = 4;
        var rgba = new byte[w * h * 4];
        for (int i = 0; i < w * h; i++)
        {
            rgba[i * 4 + 0] = (byte)(i * 16);
            rgba[i * 4 + 1] = (byte)(255 - i * 16);
            rgba[i * 4 + 2] = (byte)(i % 2 == 0 ? 200 : 10);
            rgba[i * 4 + 3] = (byte)(i < 8 ? 255 : 128);
        }
        // CodeWalker convention: x.ytd.xml + folder "x" with the DDS files
        dir.Write("ytd/testdict/test_tex.dds", Dds(w, h, rgba));
        var xml = dir.Write("ytd/testdict.ytd.xml", """
            <?xml version="1.0" encoding="UTF-8"?>
            <TextureDictionary>
              <Item>
                <Name>test_tex</Name>
                <Unk32 value="0" />
                <Usage>DEFAULT</Usage>
                <UsageFlags>UNK24</UsageFlags>
                <ExtraFlags value="0" />
                <Width value="4" />
                <Height value="4" />
                <MipLevels value="1" />
                <Format>D3DFMT_A8R8G8B8</Format>
                <FileName>test_tex.dds</FileName>
              </Item>
            </TextureDictionary>
            """);
        var ytd = dir.File("out/testdict.ytd");
        sc.Call("meta.from_xml", J.O(("xml_file", xml), ("out", ytd)));

        var list = sc.Call("ytd.list", J.O(("file", ytd)));
        var tex = list["textures"]!.AsArray().Single()!;
        Assert.Equal("test_tex", tex["name"]!.GetValue<string>());
        Assert.Equal(4, tex["width"]!.GetValue<int>());
        Assert.Equal(4, tex["height"]!.GetValue<int>());
        Assert.Equal("D3DFMT_A8R8G8B8", tex["format"]!.GetValue<string>());
        Assert.Equal(1, tex["mips"]!.GetValue<int>());
        Assert.Equal(64, tex["size"]!.GetValue<long>());

        var png = dir.File("out/test_tex.png");
        var ex = sc.Call("ytd.export", J.O(("file", ytd), ("texture", "TEST_TEX"), ("out", png)));
        Assert.Equal(4, ex["width"]!.GetValue<int>());
        var (pw, ph, prgba) = DecodePng(File.ReadAllBytes(png));
        Assert.Equal((4, 4), (pw, ph));
        Assert.Equal(rgba, prgba);

        Assert.Equal("ytd.texture_not_found", sc.Fail("ytd.export", J.O(("file", ytd), ("texture", "nope"), ("out", png))));

        // also through an archive
        var rpf = dir.File("tex.rpf");
        sc.Call("rpf.create", J.O(("out", rpf), ("files", J.A(J.O(("entry", "stream/testdict.ytd"), ("file", ytd))))));
        var list2 = sc.Call("ytd.list", J.O(("path", rpf), ("entry", "stream/testdict.ytd")));
        Assert.Equal("test_tex", list2["textures"]![0]!["name"]!.GetValue<string>());
    }

    private const string YdrXml = """
        <?xml version="1.0" encoding="UTF-8"?>
        <Drawable>
          <Name>gtaformats_quad</Name>
          <BoundingSphereCenter x="0.5" y="0.5" z="0.5" />
          <BoundingSphereRadius value="1" />
          <BoundingBoxMin x="0" y="0" z="0" />
          <BoundingBoxMax x="1" y="1" z="1" />
          <LodDistHigh value="100" />
          <LodDistMed value="100" />
          <LodDistLow value="100" />
          <LodDistVlow value="100" />
          <FlagsHigh value="1" />
          <FlagsMed value="0" />
          <FlagsLow value="0" />
          <FlagsVlow value="0" />
          <ShaderGroup>
            <Shaders>
              <Item>
                <Name>default</Name>
                <FileName>default.sps</FileName>
                <RenderBucket value="0" />
              </Item>
            </Shaders>
          </ShaderGroup>
          <DrawableModelsHigh>
            <Item>
              <RenderMask value="255" />
              <Flags value="0" />
              <HasSkin value="0" />
              <BoneIndex value="0" />
              <Unknown1 value="0" />
              <Geometries>
                <Item>
                  <ShaderIndex value="0" />
                  <BoundingBoxMin x="0" y="0" z="0" w="0" />
                  <BoundingBoxMax x="1" y="1" z="1" w="0" />
                  <VertexBuffer>
                    <Flags value="0" />
                    <Layout type="GTAV1">
                      <Position />
                      <Normal />
                      <TexCoord0 />
                    </Layout>
                    <Data>
                      0 0 0   0 0 1   0 0
                      1 0 0   0 0 1   1 0
                      1 1 0   0 0 1   1 1
                      0 1 1   0 0 1   0 1
                    </Data>
                  </VertexBuffer>
                  <IndexBuffer>
                    <Data>
                      0 1 2 0 2 3
                    </Data>
                  </IndexBuffer>
                </Item>
              </Geometries>
            </Item>
          </DrawableModelsHigh>
        </Drawable>
        """;

    [Fact]
    public void Ydr_FromXml_ToGlb()
    {
        using var dir = new TempDir();
        using var sc = new Sidecar();
        var ydr = dir.File("gtaformats_quad.ydr");
        sc.Call("meta.from_xml", J.O(("xml", YdrXml), ("out", ydr)));
        var glbPath = dir.File("quad.glb");
        var r = sc.Call("ydr.to_gltf", J.O(("file", ydr), ("out", glbPath)));
        Assert.Equal(1, r["meshes"]!.GetValue<int>());
        Assert.Equal(4, r["vertices"]!.GetValue<long>());
        Assert.Equal(2, r["triangles"]!.GetValue<long>());

        var (json, bin) = GlbCheck.Parse(File.ReadAllBytes(glbPath));
        var pos = GlbCheck.PositionAccessor(json);
        Assert.Equal(4, pos["count"]!.GetValue<int>());
        // Z-up (0..1 on every axis) → Y-up: x stays, y = z, z = -y
        Assert.Equal(new[] { 0f, 0f, -1f }, pos["min"]!.AsArray().Select(n => n!.GetValue<float>()).ToArray());
        Assert.Equal(new[] { 1f, 1f, 0f }, pos["max"]!.AsArray().Select(n => n!.GetValue<float>()).ToArray());
        GlbCheck.CheckIndices(json, bin, 4);

        Assert.Equal("ydr.no_geometry", sc.Fail("ydr.to_gltf", J.O(("file", ydr), ("out", glbPath), ("lod", "low"))));
        var txt = dir.Write("x.ydr", "not a resource");
        Assert.Equal("ydr.convert_failed", sc.Fail("ydr.to_gltf", J.O(("file", txt), ("out", glbPath))));
    }
}

internal static class GlbCheck
{
    /// <summary>Validates the GLB container and returns (json, bin).</summary>
    public static (JsonObject Json, byte[] Bin) Parse(byte[] glb)
    {
        Assert.Equal(0x46546C67u, BitConverter.ToUInt32(glb, 0));
        Assert.Equal(2u, BitConverter.ToUInt32(glb, 4));
        Assert.Equal((uint)glb.Length, BitConverter.ToUInt32(glb, 8));
        int jsonLen = (int)BitConverter.ToUInt32(glb, 12);
        Assert.Equal(0x4E4F534Au, BitConverter.ToUInt32(glb, 16));
        Assert.Equal(0, jsonLen % 4);
        var json = (JsonObject)JsonNode.Parse(Encoding.UTF8.GetString(glb, 20, jsonLen))!;
        int binHdr = 20 + jsonLen;
        int binLen = (int)BitConverter.ToUInt32(glb, binHdr);
        Assert.Equal(0x004E4942u, BitConverter.ToUInt32(glb, binHdr + 4));
        Assert.Equal(glb.Length, binHdr + 8 + binLen);
        var bin = glb.AsSpan(binHdr + 8, binLen).ToArray();

        Assert.Equal("2.0", json["asset"]!["version"]!.GetValue<string>());
        Assert.Equal(binLen, json["buffers"]![0]!["byteLength"]!.GetValue<int>());
        foreach (var bv in json["bufferViews"]!.AsArray())
        {
            int off = bv!["byteOffset"]!.GetValue<int>(), len = bv["byteLength"]!.GetValue<int>();
            Assert.True(off % 4 == 0 && off + len <= binLen);
        }
        foreach (var acc in json["accessors"]!.AsArray())
            Assert.InRange(acc!["bufferView"]!.GetValue<int>(), 0, json["bufferViews"]!.AsArray().Count - 1);
        Assert.NotEmpty(json["meshes"]!.AsArray());
        return (json, bin);
    }

    public static JsonObject PositionAccessor(JsonObject json)
    {
        int i = json["meshes"]![0]!["primitives"]![0]!["attributes"]!["POSITION"]!.GetValue<int>();
        var acc = (JsonObject)json["accessors"]![i]!;
        Assert.Equal(5126, acc["componentType"]!.GetValue<int>());
        Assert.Equal("VEC3", acc["type"]!.GetValue<string>());
        Assert.NotNull(acc["min"]);
        Assert.NotNull(acc["max"]);
        return acc;
    }

    public static void CheckIndices(JsonObject json, byte[] bin, int vertexCount)
    {
        var prim = json["meshes"]![0]!["primitives"]![0]!;
        var acc = json["accessors"]![prim["indices"]!.GetValue<int>()]!;
        Assert.Equal(5123, acc["componentType"]!.GetValue<int>());
        var bv = json["bufferViews"]![acc["bufferView"]!.GetValue<int>()]!;
        int off = bv["byteOffset"]!.GetValue<int>();
        int count = acc["count"]!.GetValue<int>();
        Assert.Equal(0, count % 3);
        for (int k = 0; k < count; k++)
            Assert.InRange(BitConverter.ToUInt16(bin, off + k * 2), 0, vertexCount - 1);
    }
}
