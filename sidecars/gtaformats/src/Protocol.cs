using System.Text.Json;
using System.Text.Json.Nodes;

namespace GtaFormats;

/// <summary>Constants of protocol v1 (see PROTOCOL.md).</summary>
internal static class ProtocolInfo
{
    public const int Protocol = 1;
    public const string Version = "0.1.0";
    /// <summary>Short SHA of the pinned CodeWalker commit (fetch-codewalker.ps1).</summary>
    public const string CodeWalker = "485d56bec002";
}

/// <summary>A protocol error: becomes <c>{"ok":false,"error":{code,message}}</c>.</summary>
internal sealed class GfException : Exception
{
    public string Code { get; }
    public GfException(string code, string message) : base(message) { Code = code; }
}

internal static class Errors
{
    public static GfException BadParams(string message) => new("protocol.bad_params", message);
    public static GfException NotFound(string path) => new("io.not_found", $"{path} does not exist");

    /// <summary>Maps any exception to (code, message).</summary>
    public static (string Code, string Message) Map(Exception ex) => ex switch
    {
        GfException g => (g.Code, g.Message),
        FileNotFoundException f => ("io.not_found", f.Message),
        DirectoryNotFoundException d => ("io.not_found", d.Message),
        UnauthorizedAccessException u => ("io.error", u.Message),
        IOException io => ("io.error", io.Message),
        _ => ("internal", ex.GetType().FullName + ": " + ex.Message),
    };
}

/// <summary>Typed access to a request's <c>params</c> object.</summary>
internal sealed class Params
{
    private readonly JsonObject _obj;
    public Params(JsonObject? obj) { _obj = obj ?? new JsonObject(); }

    public bool Has(string name) => _obj.TryGetPropertyValue(name, out var v) && v is not null;

    public string? OptString(string name)
    {
        if (!_obj.TryGetPropertyValue(name, out var v) || v is null) return null;
        if (v is JsonValue jv && jv.TryGetValue<string>(out var s)) return s;
        throw Errors.BadParams($"'{name}' must be a string");
    }

    public string String(string name)
    {
        var s = OptString(name);
        if (string.IsNullOrEmpty(s)) throw Errors.BadParams($"'{name}' is required");
        return s;
    }

    public bool Bool(string name, bool def)
    {
        if (!_obj.TryGetPropertyValue(name, out var v) || v is null) return def;
        if (v is JsonValue jv && jv.TryGetValue<bool>(out var b)) return b;
        throw Errors.BadParams($"'{name}' must be a boolean");
    }

    public int Int(string name, int def)
    {
        if (!_obj.TryGetPropertyValue(name, out var v) || v is null) return def;
        if (v is JsonValue jv)
        {
            if (jv.TryGetValue<int>(out var i)) return i;
            if (jv.TryGetValue<long>(out var l) && l is >= int.MinValue and <= int.MaxValue) return (int)l;
            if (jv.TryGetValue<double>(out var d) && d == Math.Floor(d) && d is >= int.MinValue and <= int.MaxValue) return (int)d;
        }
        throw Errors.BadParams($"'{name}' must be an integer");
    }

    public JsonArray? OptArray(string name)
    {
        if (!_obj.TryGetPropertyValue(name, out var v) || v is null) return null;
        if (v is JsonArray a) return a;
        throw Errors.BadParams($"'{name}' must be an array");
    }

    /// <summary>An absolute file path parameter, normalised with <see cref="Path.GetFullPath(string)"/>.</summary>
    public string FilePath(string name)
    {
        var s = String(name);
        return NormalizePath(s, name);
    }

    public string? OptFilePath(string name)
    {
        var s = OptString(name);
        return string.IsNullOrEmpty(s) ? null : NormalizePath(s, name);
    }

    private static string NormalizePath(string s, string name)
    {
        if (!Path.IsPathFullyQualified(s)) throw Errors.BadParams($"'{name}' must be an absolute path: {s}");
        try { return Path.GetFullPath(s); }
        catch (Exception ex) { throw Errors.BadParams($"'{name}' is not a valid path: {ex.Message}"); }
    }
}

internal static class Json
{
    // Relaxed escaping keeps paths/messages readable; control characters (incl. \n) are still escaped,
    // so every message stays on one line.
    public static readonly JsonSerializerOptions Compact = new()
    {
        WriteIndented = false,
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    public static string Line(JsonNode node) => node.ToJsonString(Compact);

    public static JsonObject Ok(JsonNode? id, JsonNode result) => new()
    {
        ["id"] = id?.DeepClone(),
        ["ok"] = true,
        ["result"] = result,
    };

    public static JsonObject Error(JsonNode? id, string code, string message) => new()
    {
        ["id"] = id?.DeepClone(),
        ["ok"] = false,
        ["error"] = new JsonObject { ["code"] = code, ["message"] = message },
    };
}
