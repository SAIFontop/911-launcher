using System.Diagnostics;
using System.Text;
using System.Text.Json.Nodes;
using Xunit;

namespace GtaFormats.Tests;

/// <summary>Runs gtaformats.exe as a real child process and talks protocol v1 over stdio.</summary>
public sealed class Sidecar : IDisposable
{
    public Process Process { get; }
    public JsonObject Hello { get; }
    private readonly StringBuilder _stderr = new();
    private int _nextId = 1;

    public static string ExePath
    {
        get
        {
            // GTAFORMATS_EXE: run the suite against a published build (packaging checks the trimmed,
            // self-contained exe this way: scripts/package.ps1).
            var p = Environment.GetEnvironmentVariable("GTAFORMATS_EXE") is { Length: > 0 } env
                ? env
                : Path.Combine(AppContext.BaseDirectory, "gtaformats.exe");
            if (!File.Exists(p)) throw new FileNotFoundException("gtaformats.exe not found next to the tests", p);
            return p;
        }
    }

    public Sidecar(params string[] args)
    {
        var psi = new ProcessStartInfo(ExePath)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
            StandardOutputEncoding = new UTF8Encoding(false),
            StandardErrorEncoding = new UTF8Encoding(false),
            StandardInputEncoding = new UTF8Encoding(false),
        };
        foreach (var a in args) psi.ArgumentList.Add(a);
        Process = Process.Start(psi)!;
        Process.ErrorDataReceived += (_, e) => { if (e.Data is not null) lock (_stderr) _stderr.AppendLine(e.Data); };
        Process.BeginErrorReadLine();
        Hello = (JsonObject)JsonNode.Parse(ReadLine(TimeSpan.FromSeconds(30)))!;
    }

    public string Stderr { get { lock (_stderr) return _stderr.ToString(); } }

    public void SendRaw(string line)
    {
        Process.StandardInput.Write(line + "\n");
        Process.StandardInput.Flush();
    }

    public string ReadLine(TimeSpan timeout)
    {
        var t = Process.StandardOutput.ReadLineAsync();
        if (!t.Wait(timeout)) throw new TimeoutException("no line from sidecar; stderr:\n" + Stderr);
        return t.Result ?? throw new EndOfStreamException("sidecar closed stdout; stderr:\n" + Stderr);
    }

    /// <summary>Sends a request and returns the full response object.</summary>
    public JsonObject Request(string method, JsonObject? @params = null, int timeoutSeconds = 120)
    {
        var id = _nextId++;
        var req = new JsonObject { ["id"] = id, ["method"] = method };
        if (@params is not null) req["params"] = @params;
        SendRaw(req.ToJsonString());
        var resp = (JsonObject)JsonNode.Parse(ReadLine(TimeSpan.FromSeconds(timeoutSeconds)))!;
        Assert.Equal(id, resp["id"]!.GetValue<int>());
        return resp;
    }

    /// <summary>Sends a request that must succeed; returns <c>result</c>.</summary>
    public JsonObject Call(string method, JsonObject? @params = null, int timeoutSeconds = 120)
    {
        var resp = Request(method, @params, timeoutSeconds);
        Assert.True(resp["ok"]!.GetValue<bool>(), $"{method} failed: {resp.ToJsonString()}\nstderr:\n{Stderr}");
        return (JsonObject)resp["result"]!;
    }

    /// <summary>Sends a request that must fail; returns the error code.</summary>
    public string Fail(string method, JsonObject? @params = null)
    {
        var resp = Request(method, @params);
        Assert.False(resp["ok"]!.GetValue<bool>(), $"{method} unexpectedly succeeded: {resp.ToJsonString()}");
        return resp["error"]!["code"]!.GetValue<string>();
    }

    public bool WaitForExit(TimeSpan timeout) => Process.WaitForExit((int)timeout.TotalMilliseconds);

    public void Dispose()
    {
        try
        {
            if (!Process.HasExited)
            {
                try { Process.StandardInput.Close(); } catch { }
                if (!Process.WaitForExit(3000)) Process.Kill(true);
            }
        }
        catch { }
        Process.Dispose();
    }
}

/// <summary>A unique temp directory, deleted on dispose.</summary>
public sealed class TempDir : IDisposable
{
    public string Path { get; }

    public TempDir()
    {
        Path = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "gtaformats-tests", Guid.NewGuid().ToString("N")[..12]);
        Directory.CreateDirectory(Path);
    }

    public string File(string name) => System.IO.Path.Combine(Path, name.Replace('/', '\\'));

    public string Write(string name, byte[] data)
    {
        var p = File(name);
        Directory.CreateDirectory(System.IO.Path.GetDirectoryName(p)!);
        System.IO.File.WriteAllBytes(p, data);
        return p;
    }

    public string Write(string name, string text) => Write(name, new UTF8Encoding(false).GetBytes(text));

    public void Dispose()
    {
        try { Directory.Delete(Path, true); } catch { }
    }
}

internal static class J
{
    public static JsonObject O(params (string Key, JsonNode? Value)[] props)
    {
        var o = new JsonObject();
        foreach (var (k, v) in props) o[k] = v;
        return o;
    }

    public static JsonArray A(params JsonNode?[] items) => new(items);

    public static IEnumerable<JsonObject> Entries(JsonObject listResult) =>
        listResult["entries"]!.AsArray().Select(e => (JsonObject)e!);

    public static JsonObject? Entry(JsonObject listResult, string path) =>
        Entries(listResult).FirstOrDefault(e => string.Equals(e["path"]!.GetValue<string>(), path, StringComparison.OrdinalIgnoreCase));
}

/// <summary>A test that needs the real GTA V Legacy install; skipped when the folder is absent. Read-only.</summary>
public sealed class RealInstallFactAttribute : FactAttribute
{
    public const string GtaPath = @"C:\Program Files\Rockstar Games\Grand Theft Auto V Legacy";

    public RealInstallFactAttribute()
    {
        if (!File.Exists(System.IO.Path.Combine(GtaPath, "GTA5.exe")))
            Skip = "real-install, read-only: GTA V Legacy not found at " + GtaPath;
    }
}
