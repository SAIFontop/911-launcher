using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading.Channels;

namespace GtaFormats;

internal static class Program
{
    private static readonly UTF8Encoding Utf8NoBom = new(false);

    public static int Main(string[] args)
    {
        // stdout is reserved for protocol lines: keep a private writer, send Console.Out to stderr
        // so anything CodeWalker (or the runtime) prints cannot corrupt the stream.
        var stderr = new StreamWriter(Console.OpenStandardError(), Utf8NoBom) { AutoFlush = true };
        Console.SetError(stderr);
        Console.SetOut(stderr);

        int idleSeconds = 60;
        string? keysCache = null;
        for (int i = 0; i < args.Length; i++)
        {
            switch (args[i])
            {
                case "--idle" when i + 1 < args.Length && int.TryParse(args[i + 1], out var s) && s >= 0:
                    idleSeconds = s; i++; break;
                case "--keys-cache" when i + 1 < args.Length && args[i + 1].Length > 0:
                    keysCache = args[i + 1]; i++; break;
                default:
                    stderr.WriteLine($"gtaformats: bad command line argument '{args[i]}'. Usage: gtaformats.exe [--idle <seconds>] [--keys-cache <dir>]");
                    return 2;
            }
        }

        StreamWriter stdout;
        StreamReader stdin;
        Session session;
        try
        {
            stdout = new StreamWriter(Console.OpenStandardOutput(), Utf8NoBom, 1 << 16) { AutoFlush = false, NewLine = "\n" };
            stdin = new StreamReader(Console.OpenStandardInput(), Utf8NoBom, false, 1 << 16);
            session = new Session(keysCache is null ? null : Path.GetFullPath(keysCache));
        }
        catch (Exception ex)
        {
            stderr.WriteLine("gtaformats: fatal startup error: " + ex);
            return 3;
        }

        var server = new Server(session);

        var hello = new JsonObject
        {
            ["type"] = "hello",
            ["protocol"] = ProtocolInfo.Protocol,
            ["version"] = ProtocolInfo.Version,
            ["codewalker"] = ProtocolInfo.CodeWalker,
            ["pid"] = Environment.ProcessId,
        };
        WriteLine(stdout, Json.Line(hello));

        // stdin is read on a background thread so the main loop can time out (idle auto-exit).
        var lines = Channel.CreateUnbounded<string?>(new UnboundedChannelOptions { SingleReader = true, SingleWriter = true });
        var readerThread = new Thread(() =>
        {
            try
            {
                string? line;
                while ((line = stdin.ReadLine()) is not null)
                    lines.Writer.TryWrite(line);
            }
            catch (Exception ex) { Console.Error.WriteLine("gtaformats: stdin read failed: " + ex.Message); }
            lines.Writer.TryWrite(null); // EOF marker
        }) { IsBackground = true, Name = "stdin" };
        readerThread.Start();

        while (true)
        {
            string? line;
            if (!TryReceive(lines.Reader, idleSeconds, out line))
            {
                Console.Error.WriteLine($"gtaformats: idle for {idleSeconds} s, exiting");
                return 0;
            }
            if (line is null) return 0; // EOF
            if (line.Length > 0 && line[^1] == '\r') line = line[..^1];
            if (string.IsNullOrWhiteSpace(line)) continue;

            var (response, exit) = server.Handle(line);
            WriteLine(stdout, response);
            if (exit) return 0;
        }
    }

    private static bool TryReceive(ChannelReader<string?> reader, int idleSeconds, out string? line)
    {
        if (reader.TryRead(out line)) return true;
        using var cts = new CancellationTokenSource();
        if (idleSeconds > 0) cts.CancelAfter(TimeSpan.FromSeconds(idleSeconds));
        try
        {
            line = reader.ReadAsync(cts.Token).AsTask().GetAwaiter().GetResult();
            return true;
        }
        catch (OperationCanceledException)
        {
            line = null;
            return false;
        }
    }

    private static void WriteLine(StreamWriter w, string line)
    {
        w.Write(line);
        w.Write('\n');
        w.Flush();
    }
}

/// <summary>Parses one request line, dispatches it, and builds the response line.</summary>
internal sealed class Server
{
    private readonly Session _s;
    private readonly Dictionary<string, Func<Params, JsonNode>> _methods;
    private bool _shutdown;

    public Server(Session session)
    {
        _s = session;
        _methods = new(StringComparer.Ordinal)
        {
            ["ping"] = _ => new JsonObject
            {
                ["protocol"] = ProtocolInfo.Protocol,
                ["version"] = ProtocolInfo.Version,
                ["keys_loaded"] = _s.KeysLoaded,
            },
            ["init"] = p => Keys.Init(_s, p),
            ["rpf.list"] = p => RpfOps.List(_s, p),
            ["rpf.extract"] = p => RpfOps.Extract(_s, p),
            ["rpf.replace"] = p => RpfOps.Replace(_s, p),
            ["rpf.delete"] = p => RpfOps.Delete(_s, p),
            ["rpf.create"] = p => RpfOps.Create(_s, p),
            ["rpf.validate"] = p => RpfOps.Validate(_s, p),
            ["meta.to_xml"] = p => MetaOps.ToXml(_s, p),
            ["meta.from_xml"] = p => MetaOps.FromXml(_s, p),
            ["ytd.list"] = p => TextureOps.List(_s, p),
            ["ytd.export"] = p => TextureOps.Export(_s, p),
            ["ydr.to_gltf"] = p => DrawableOps.ToGltf(_s, p),
            ["oiv.read"] = p => OivOps.Read(p),
            ["shutdown"] = _ => { _shutdown = true; return new JsonObject { ["bye"] = true }; },
        };
    }

    public (string Line, bool Exit) Handle(string line)
    {
        JsonObject? req;
        try
        {
            req = JsonNode.Parse(line, documentOptions: new JsonDocumentOptions { MaxDepth = 256 }) as JsonObject;
        }
        catch (JsonException ex)
        {
            return (Json.Line(Json.Error(null, "protocol.bad_json", "invalid JSON: " + ex.Message)), false);
        }
        if (req is null)
            return (Json.Line(Json.Error(null, "protocol.bad_json", "request must be a JSON object")), false);
        if (!req.TryGetPropertyValue("id", out var id) || id is null || !IsValidId(id))
            return (Json.Line(Json.Error(null, "protocol.bad_json", "request has no string or integer 'id'")), false);

        string? method = null;
        if (req.TryGetPropertyValue("method", out var m) && m is JsonValue mv) mv.TryGetValue(out method);
        if (method is null || !_methods.TryGetValue(method, out var handler))
            return (Json.Line(Json.Error(id, "protocol.unknown_method", $"unknown method '{method ?? "(none)"}'")), false);

        JsonObject? paramsObj = null;
        if (req.TryGetPropertyValue("params", out var pnode) && pnode is not null)
        {
            paramsObj = pnode as JsonObject;
            if (paramsObj is null)
                return (Json.Line(Json.Error(id, "protocol.bad_params", "'params' must be an object")), false);
        }

        var sw = System.Diagnostics.Stopwatch.StartNew();
        try
        {
            var result = handler(new Params(paramsObj));
            Console.Error.WriteLine($"gtaformats: {method} ok ({sw.ElapsedMilliseconds} ms)");
            return (Json.Line(Json.Ok(id, result)), _shutdown);
        }
        catch (Exception ex)
        {
            var (code, message) = Errors.Map(ex);
            Console.Error.WriteLine($"gtaformats: {method} failed: {code}: {message}" + (code == "internal" ? "\n" + ex : ""));
            return (Json.Line(Json.Error(id, code, message)), false);
        }
    }

    private static bool IsValidId(JsonNode id)
    {
        if (id is not JsonValue v) return false;
        return v.GetValueKind() is JsonValueKind.String or JsonValueKind.Number;
    }
}
