using System.Diagnostics;
using System.Text.Json.Nodes;
using Xunit;

namespace GtaFormats.Tests;

public class ProtocolTests
{
    [Fact]
    public void Hello_IsFirstLine_WithProtocol1()
    {
        using var sc = new Sidecar();
        Assert.Equal("hello", sc.Hello["type"]!.GetValue<string>());
        Assert.Equal(1, sc.Hello["protocol"]!.GetValue<int>());
        Assert.Equal("0.1.0", sc.Hello["version"]!.GetValue<string>());
        Assert.Equal("485d56bec002", sc.Hello["codewalker"]!.GetValue<string>());
        Assert.Equal(sc.Process.Id, sc.Hello["pid"]!.GetValue<int>());
    }

    [Fact]
    public void Ping_ReturnsProtocolAndKeysState()
    {
        using var sc = new Sidecar();
        var r = sc.Call("ping");
        Assert.Equal(1, r["protocol"]!.GetValue<int>());
        Assert.False(r["keys_loaded"]!.GetValue<bool>());
    }

    [Fact]
    public void StringIds_AreEchoedVerbatim()
    {
        using var sc = new Sidecar();
        sc.SendRaw("{\"id\":\"abc-7\",\"method\":\"ping\"}");
        var resp = JsonNode.Parse(sc.ReadLine(TimeSpan.FromSeconds(10)))!;
        Assert.Equal("abc-7", resp["id"]!.GetValue<string>());
        Assert.True(resp["ok"]!.GetValue<bool>());
    }

    [Fact]
    public void UnknownMethod_ReturnsUnknownMethod()
    {
        using var sc = new Sidecar();
        Assert.Equal("protocol.unknown_method", sc.Fail("no.such.method"));
    }

    [Fact]
    public void BadJson_ReturnsBadJsonWithNullId()
    {
        using var sc = new Sidecar();
        foreach (var bad in new[] { "{not json", "[1,2,3]", "{\"method\":\"ping\"}" })
        {
            sc.SendRaw(bad);
            var resp = JsonNode.Parse(sc.ReadLine(TimeSpan.FromSeconds(10)))!.AsObject();
            Assert.True(resp.ContainsKey("id"));
            Assert.Null(resp["id"]);
            Assert.False(resp["ok"]!.GetValue<bool>());
            Assert.Equal("protocol.bad_json", resp["error"]!["code"]!.GetValue<string>());
        }
        // still alive afterwards
        sc.Call("ping");
    }

    [Fact]
    public void MissingParam_ReturnsBadParams()
    {
        using var sc = new Sidecar();
        Assert.Equal("protocol.bad_params", sc.Fail("rpf.list", new JsonObject()));
        Assert.Equal("protocol.bad_params", sc.Fail("rpf.list", J.O(("path", "relative\\x.rpf"))));
    }

    [Fact]
    public void PipelinedRequests_AnswerInOrder()
    {
        using var sc = new Sidecar();
        for (int i = 0; i < 5; i++) sc.SendRaw($"{{\"id\":{100 + i},\"method\":\"ping\"}}");
        for (int i = 0; i < 5; i++)
        {
            var resp = JsonNode.Parse(sc.ReadLine(TimeSpan.FromSeconds(10)))!;
            Assert.Equal(100 + i, resp["id"]!.GetValue<int>());
        }
    }

    [Fact]
    public void Shutdown_RepliesThenExitsWithZero()
    {
        using var sc = new Sidecar();
        var r = sc.Call("shutdown");
        Assert.True(r["bye"]!.GetValue<bool>());
        Assert.True(sc.WaitForExit(TimeSpan.FromSeconds(10)));
        Assert.Equal(0, sc.Process.ExitCode);
    }

    [Fact]
    public void StdinEof_ExitsWithZero()
    {
        using var sc = new Sidecar();
        sc.Process.StandardInput.Close();
        Assert.True(sc.WaitForExit(TimeSpan.FromSeconds(10)));
        Assert.Equal(0, sc.Process.ExitCode);
    }

    [Fact]
    public void IdleTimeout_ExitsByItself()
    {
        var sw = Stopwatch.StartNew();
        using var sc = new Sidecar("--idle", "2");
        sc.Call("ping"); // the idle clock restarts after this response
        Assert.True(sc.WaitForExit(TimeSpan.FromSeconds(6)), "did not exit after --idle 2");
        Assert.Equal(0, sc.Process.ExitCode);
        Assert.InRange(sw.Elapsed.TotalSeconds, 1.5, 6);
    }

    [Fact]
    public void BadCommandLine_ExitsWithTwo()
    {
        var psi = new ProcessStartInfo(Sidecar.ExePath, "--bogus")
        {
            RedirectStandardOutput = true, RedirectStandardError = true, UseShellExecute = false, CreateNoWindow = true,
        };
        using var p = Process.Start(psi)!;
        var stdout = p.StandardOutput.ReadToEnd();
        p.WaitForExit(10000);
        Assert.Equal(2, p.ExitCode);
        Assert.Equal("", stdout); // nothing but protocol on stdout
    }
}
