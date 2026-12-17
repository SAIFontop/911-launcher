using System.Security.Cryptography;
using System.Text.Json.Nodes;
using CodeWalker.GameFiles;

namespace GtaFormats;

/// <summary>Process-wide state: keys, the write-protected GTA folder, options.</summary>
internal sealed class Session
{
    public Session(string? keysCacheDir) { KeysCacheDir = keysCacheDir; }

    public string? KeysCacheDir { get; }
    public bool KeysLoaded { get; set; }

    private readonly List<string> _protected = new();

    /// <summary>Records a folder that no method may write into (the GTA install).</summary>
    public void Protect(string folder)
    {
        var full = WithSeparator(Path.GetFullPath(folder));
        if (!_protected.Contains(full, StringComparer.OrdinalIgnoreCase)) _protected.Add(full);
    }

    /// <summary>Throws <c>rpf.write_refused</c> if <paramref name="target"/> is inside a protected folder.</summary>
    public void EnsureWritable(string target)
    {
        var full = Path.GetFullPath(target);
        var withSep = WithSeparator(full);
        foreach (var p in _protected)
        {
            if (withSep.StartsWith(p, StringComparison.OrdinalIgnoreCase))
                throw new GfException("rpf.write_refused", $"refusing to write {full}: it is inside the protected GTA folder {p.TrimEnd('\\', '/')}");
        }
    }

    private static string WithSeparator(string p) =>
        p.EndsWith(Path.DirectorySeparatorChar) || p.EndsWith(Path.AltDirectorySeparatorChar) ? p : p + Path.DirectorySeparatorChar;

    /// <summary>Throws <c>keys.missing</c> when an encrypted archive is opened before <c>init</c>.</summary>
    public void RequireKeys(string what)
    {
        if (!KeysLoaded)
            throw new GfException("keys.missing", $"{what} is encrypted; call init with the GTA V folder first");
    }
}

internal static class Keys
{
    public static JsonNode Init(Session s, Params p)
    {
        var gta = p.FilePath("gta_path");
        // Protect first: even if loading the keys fails, the folder stays write-protected.
        s.Protect(gta);

        var sw = System.Diagnostics.Stopwatch.StartNew();
        if (!Directory.Exists(gta)) throw Errors.NotFound(gta);
        var exe = Path.Combine(gta, "GTA5.exe");
        if (!File.Exists(exe)) throw new GfException("io.not_found", $"GTA5.exe not found in {gta}");

        bool fromCache = false;
        string? cacheFile = null;
        string? cachedKey = null;
        if (s.KeysCacheDir is not null)
        {
            try
            {
                string hash;
                using (var fs = new FileStream(exe, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, 1 << 20))
                    hash = Convert.ToHexString(SHA256.HashData(fs)).ToLowerInvariant();
                cacheFile = Path.Combine(s.KeysCacheDir, $"gta5keys-{hash}.txt");
                if (File.Exists(cacheFile)) cachedKey = File.ReadAllText(cacheFile).Trim();
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
            {
                Console.Error.WriteLine("gtaformats: keys cache unavailable: " + ex.Message);
                cacheFile = null;
            }
        }

        s.KeysLoaded = false;
        if (!string.IsNullOrEmpty(cachedKey))
        {
            try
            {
                GTA5Keys.LoadFromPath(gta, false, cachedKey);
                fromCache = VerifyKeys();
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine("gtaformats: cached keys rejected, reloading from GTA5.exe: " + ex.Message);
            }
        }

        if (!fromCache)
        {
            try
            {
                // Reads GTA5.exe (read-only) and derives the NG tables from CodeWalker's embedded magic.dat.
                GTA5Keys.LoadFromPath(gta, false, null);
            }
            catch (Exception ex) when (ex is FileNotFoundException)
            {
                throw new GfException("io.not_found", ex.Message);
            }
            catch (Exception ex)
            {
                throw new GfException("keys.load_failed", "GTA5.exe did not provide the keys: " + ex.Message);
            }
            if (!VerifyKeys()) throw new GfException("keys.load_failed", "GTA5.exe did not provide the keys (AES key not found)");

            if (cacheFile is not null)
            {
                try
                {
                    Directory.CreateDirectory(Path.GetDirectoryName(cacheFile)!);
                    s.EnsureWritable(cacheFile);
                    File.WriteAllText(cacheFile, Convert.ToBase64String(GTA5Keys.PC_AES_KEY));
                }
                catch (Exception ex)
                {
                    Console.Error.WriteLine("gtaformats: could not write keys cache: " + ex.Message);
                }
            }
        }

        s.KeysLoaded = true;
        return new JsonObject
        {
            ["keys_loaded"] = true,
            ["from_cache"] = fromCache,
            ["elapsed_ms"] = sw.ElapsedMilliseconds,
        };
    }

    /// <summary>The AES key must match CodeWalker's known SHA-1 of the real key; the rest must be present.</summary>
    private static bool VerifyKeys() =>
        GTA5Keys.PC_AES_KEY is { Length: 32 }
        && SHA1.HashData(GTA5Keys.PC_AES_KEY).AsSpan().SequenceEqual(GTA5KeyHashes.PC_AES_KEY_HASH)
        && GTA5Keys.PC_NG_KEYS is { Length: > 0 } && GTA5Keys.PC_NG_DECRYPT_TABLES is { Length: 17 } && GTA5Keys.PC_LUT is { Length: 256 };
}
