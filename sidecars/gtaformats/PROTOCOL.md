# `gtaformats` sidecar — protocol v1

`gtaformats.exe` is a small .NET 10 console program built on CodeWalker.Core. It reads and writes
GTA V formats (RPF archives, META/PSO/RBF, YTD textures, YDR models, OIV packages) for the launcher.
The launcher talks to it through **line-delimited JSON over stdin/stdout**. This document is the
contract; `crates/l911-files/src/sidecar.rs` is the reference client and
`sidecars/gtaformats/tests` checks the server side.

Spec: `docs/SYSTEM.md` §2.2. Consumers: `l911-files` (RPF browser, editor), `l911-mods` (installs, OIV).

---

## 1. Transport

| | |
|---|---|
| Encoding | UTF-8, no BOM, both directions |
| Framing | one JSON object per line, terminated by `\n` (a trailing `\r` is ignored). Never pretty-printed. |
| stdin | requests from the client |
| stdout | the `hello` line, then responses. **Nothing else is ever written to stdout.** |
| stderr | free-form diagnostic log lines (the client may forward them to its log). Never parsed. |
| Order | requests are executed **one at a time, in the order received**. A client may pipeline several requests; responses come back in the same order and always carry the request `id`. |
| Max line | 64 MiB per request line. Responses have no hard limit (an `rpf.list` of `update.rpf` is a few MB). |

### Lifetime
- Started on demand by the client. Command line: `gtaformats.exe [--idle <seconds>] [--keys-cache <dir>]`
  (`--idle 0` disables auto-exit; default **60**).
- First line written: the `hello` (§2). The client must wait for it before relying on the process.
- **Auto-exit:** after `--idle` seconds with no request in progress and none received, the process
  exits with code `0`. The idle clock restarts when a response is written.
- Closing stdin (EOF) also makes it exit with code `0` after the current request.
- `shutdown` request: replies, then exits with code `0`.
- Exit codes: `0` normal, `2` bad command line, `3` fatal startup error (message on stderr).
- A client that sees the process exit while requests are pending must treat them as failed with
  `protocol.exited` and may respawn and retry (all methods except `rpf.replace`/`rpf.delete`/
  `rpf.create` without a fresh output path are idempotent).

## 2. Messages

### hello (server → client, once, first line)
```json
{"type":"hello","protocol":1,"version":"0.1.0","codewalker":"485d56bec002","pid":1234}
```
- `protocol`: integer, bumped on any breaking change. **Client rule:** refuse (kill the process,
  report `files.sidecar_protocol`) if `protocol` differs from the one it was built for.
- `version`: the sidecar's own version. `codewalker`: the CodeWalker commit it was built from.

### request (client → server)
```json
{"id":"7","method":"rpf.list","params":{"path":"C:\\mods\\update.rpf"}}
```
- `id`: string or integer chosen by the client, echoed back verbatim. Must be unique among pending requests.
- `method`: one of §3. `params`: object (may be omitted when a method has no parameters).
- Unknown fields in `params` are ignored (forward compatible).

### response (server → client)
```json
{"id":"7","ok":true,"result":{ … }}
{"id":"7","ok":false,"error":{"code":"rpf.entry_not_found","message":"common/data/x.dat is not in the archive"}}
```
- Exactly one response per request.
- A request line that is not valid JSON, not a JSON object, or has no string/number `id`, gets
  `{"id":null,"ok":false,"error":{"code":"protocol.bad_json",…}}`. Empty (whitespace-only) lines are ignored (no response).
- A missing or unknown `method` gets `protocol.unknown_method`; `params` that is not an object gets `protocol.bad_params`.
- Strings are UTF-8 with minimal escaping (non-ASCII is written as-is; control characters, `"` and `\` are escaped),
  so a response never contains a raw newline.

### Conventions
- **File paths** (`path`, `file`, `out`, …) are absolute Windows paths (a relative path is
  `protocol.bad_params`). Paths echoed in results are normalised (`Path.GetFullPath`: `/` → `\`,
  `.`/`..` resolved).
- **Entry paths** inside an archive use `/`, are relative to the archive root, and are matched
  **case-insensitively**. A file inside a nested archive is addressed through it:
  `x64/levels/gta5/vehicles.rpf/adder.yft`.
- Sizes are bytes. Times are Unix milliseconds.
- `encryption` values: `"open"`, `"aes"`, `"ng"`, `"none"` (= unencrypted TOC, CodeWalker `NONE`).

## 3. Methods

### `ping`
→ `{ "protocol": 1, "version": "0.1.0", "keys_loaded": false }`

### `init`
Loads the GTA V crypto keys from the user's own `GTA5.exe` (read-only) through CodeWalker's
`GTA5Keys`. Needed before touching an **AES or NG encrypted** archive; `open` archives and
standalone files do not need it. With `--keys-cache <dir>` the derived keys are cached there
(keyed by the SHA-256 of `GTA5.exe`) so later starts take milliseconds instead of seconds.
- params: `{ "gta_path": "C:\\Program Files\\Rockstar Games\\Grand Theft Auto V Legacy" }`
- result: `{ "keys_loaded": true, "from_cache": false, "elapsed_ms": 2140 }`
- It also records `gta_path` as **write-protected**: every method that writes refuses an output
  inside that folder (`rpf.write_refused`). The sidecar never writes into the GTA install.
  The folder is recorded **before** the keys are loaded, so it stays protected even when `init` fails.
  The check is `GetFullPath` + case-insensitive prefix compare with a trailing `\` (a sibling such as
  `…\Grand Theft Auto V Legacy Mods` is not protected).
- Only the Legacy `GTA5.exe` is supported in v1 (FiveM's game); a folder with only
  `GTA5_Enhanced.exe` gives `io.not_found`.
- Keys cache: one file `gta5keys-<sha256 of GTA5.exe, lowercase hex>.txt` in `--keys-cache`, holding
  the base64 AES key (the NG tables are re-derived from CodeWalker's embedded `magic.dat`). A cached key
  is checked against CodeWalker's known key hash; a bad cache entry is ignored and rewritten.
  Measured on GTA V Legacy: ~1.5–2.5 s without cache, ~70 ms with it (most of it hashing `GTA5.exe`).
- errors: `io.not_found` (no folder / no `GTA5.exe`), `keys.load_failed`.

### `rpf.list`
- params: `{ "path": "...\\update.rpf", "recursive": true }` — `recursive` (default `true`) also
  lists inside nested `.rpf` entries.
- result:
```json
{ "path": "…", "encryption": "ng", "entry_count": 2, "entries": [
  { "path": "common/data", "kind": "dir" },
  { "path": "common/data/visualsettings.dat", "kind": "file", "size": 31720,
    "stored_size": 7410, "compressed": true, "encrypted": false },
  { "path": "x64/levels/gta5/vehicles.rpf", "kind": "rpf", "size": 1048576, "encryption": "ng" },
  { "path": "x64/levels/gta5/vehicles.rpf/adder.yft", "kind": "resource", "size": 912384,
    "resource_type": 162, "resource_version": 162 }
]}
```
  - `kind`: `dir`, `file` (binary/plain), `resource` (RSC7 resource: ydr, ytd, yft, ymap…), `rpf` (nested archive).
  - `size`: uncompressed size (resources: system + graphics size); `stored_size`: bytes in the archive
    (files and resources only). `compressed`/`encrypted`: files and resources only (resources are always compressed).
  - `resource_version`: the RSC7 version (ytd 13, ydr 165, yft 162, ymap/ymt 2, …). `resource_type` carries the
    same number (RSC7 stores no separate type; use the extension for the file type).
  - `rpf` entries: `size` is the nested archive's size; `encryption` is `null` (and no children are listed)
    when the nested archive cannot be read (e.g. NG-encrypted and `init` not called).
  - Directories are listed so empty ones are visible. Order: archive order (depth-first): a directory or
    nested archive is followed by its contents. CodeWalker keeps each directory's entries sorted by name.
  - `entry_count` = number of items in `entries`.
  - Optional `warnings: [string]` (only present when non-empty): nested archives that could not be scanned.
  - Measured: `update\update.rpf` (1.9 GB, NG, 19 048 entries recursive) lists in ~0.45 s after `init`.
- errors: `io.not_found`, `rpf.bad_header` (not an RPF7), `keys.missing` (encrypted, no `init`).

### `rpf.extract`
- params: `{ "path": "…\\update.rpf", "entry": "common/data/visualsettings.dat", "out": "C:\\tmp\\visualsettings.dat" }`
- result: `{ "out": "…", "size": 31720, "kind": "file" }` — `kind`: `file`, `resource`, or `rpf`
  (a nested archive extracted as a whole `.rpf` file).
- Plain files are written decompressed and decrypted. **Resources** are written as a complete
  standalone resource file (RSC7 header + compressed data, decrypted if needed, not recompressed), the
  form other tools and `rpf.replace` accept: a resource added with `rpf.replace`/`rpf.create` extracts
  byte-identical.
- `out` must not be inside the GTA folder. Parent directories are created. `out` is overwritten.
- errors: `rpf.entry_not_found`, `rpf.entry_is_dir`, `rpf.write_refused`, `rpf.entry_unreadable`
  (cannot decrypt/decompress), `keys.missing` (encrypted entry, no `init`), `io.error`.

### `rpf.replace`
Adds or replaces one file inside an archive.
- params: `{ "path": "…\\update.rpf", "entry": "common/data/visualsettings.dat", "file": "C:\\new.dat", "out": "…\\mods\\update\\update.rpf" }`
  - With `out`: copies `path` to `out` first (overwriting `out`), then edits **`out`** — `path` is never modified.
  - Without `out`: edits `path` in place.
  - Either way, the archive that is written must not be inside the GTA folder (`rpf.write_refused`).
  - Missing directories inside the archive are created. Entry inside a nested `.rpf` is supported.
  - A resource file (RSC7) is stored as a resource; anything else as a binary file (compressed;
    `.rpf`/`.awc` stored uncompressed, as CodeWalker does). An existing entry keeps its stored name spelling.
  - **Encryption:** CodeWalker cannot write NG-encrypted tables of contents (it only loads the NG
    *decryption* tables). When the edited archive or any archive above it in the nesting chain is NG,
    that chain is switched to `open` first — exactly what CodeWalker and OpenIV do for `mods\` copies.
    Entries that were encrypted stay encrypted and readable (with keys); sibling nested archives keep
    their encryption. Editing an NG archive therefore needs `init`. AES/open/none archives are edited as is.
  - With `out`, NG decryption keys of the copy are derived from the **source** file name, so `out` may
    have a different file name. Copying is a plain file copy: for `update.rpf` (1.9 GB) expect ~10–30 s
    (measured 25–29 s incl. the edit) — use a long client timeout for this call.
- result: `{ "out": "…", "entry": "common/data/visualsettings.dat", "size": 31800, "replaced": true, "encryption": "open" }`
  (`replaced: false` = added; `size` = bytes of `file`; `encryption` = top archive's encryption after the edit).
- errors: `io.not_found`, `rpf.bad_header`, `keys.missing`, `rpf.entry_is_dir` (entry is a directory),
  `rpf.entry_not_found` (a parent segment is a plain file), `rpf.write_refused`.

### `rpf.delete`
Removes a file (or an empty directory) inside an archive. Needed by OIV `<delete>`.
- params: `{ "path": "…\\mods\\update\\update.rpf", "entry": "common/data/x.meta" }` — edits `path` in place (same write guard).
  Deleting a nested `.rpf` file entry removes that archive. Same encryption rule as `rpf.replace`.
  Space is not reclaimed (the file does not shrink).
- result: `{ "deleted": true, "encryption": "open" }`. errors: `rpf.entry_not_found`, `rpf.dir_not_empty`, `rpf.write_refused`.

### `rpf.create`
Builds a new archive.
- params:
```json
{ "out": "C:\\…\\dlc.rpf", "encryption": "open",
  "files": [ { "entry": "data/visualsettings.dat", "file": "C:\\src\\visualsettings.dat" },
             { "entry": "stream/car.ytd", "file": "C:\\src\\car.ytd" } ],
  "dirs": ["empty/dir"] }
```
  `encryption` default `"open"` (what FiveM `mods\` and resources use; needs no keys). `"none"` is also
  accepted. `"aes"` needs `init` (`keys.missing`). `"ng"` is **not supported** (`rpf.encryption_unsupported`;
  CodeWalker has no NG encryption tables).
  `out` is overwritten if it exists. `dirs` (optional) creates empty directories. `files` are added in
  order, so an entry may go inside a nested archive added earlier in the same list
  (`{"entry":"packs/inner.rpf",…}` then `{"entry":"packs/inner.rpf/x.txt",…}`).
- result: `{ "out": "…", "entry_count": 2, "size": 8192 }` — `entry_count` = number of `files` added.
- errors: `io.not_found` (a source file), `protocol.bad_params`, `rpf.encryption_unsupported`, `keys.missing`, `rpf.write_refused`.

### `rpf.validate`
- params: `{ "path": "…", "deep": true }` — `deep` (default `true`) reads every file entry
  (decrypt + decompress + resource header check); otherwise only the header and table of contents.
- result:
```json
{ "ok": false, "encryption": "open", "entry_count": 12, "checked": 10,
  "problems": [ { "entry": "data/a.ymt", "code": "rpf.entry_unreadable", "message": "…" } ] }
```
  A bad header is **not** an error response: it is `{ "ok": false, "encryption": null, "entry_count": 0, "checked": 0,
  "problems": [{ "entry": "", "code": "rpf.bad_header", … }] }` (`encryption` is set when the magic is right but the
  table of contents cannot be read). Only `io.not_found` (and `keys.missing` for an encrypted top archive without
  `init`) are returned as errors.
  - `entry_count`: all entries, recursively through nested archives. `checked`: file/resource entries read (0 when `deep:false`).
  - Problem codes: `rpf.bad_header` (top archive, or a nested `.rpf` that cannot be read), `rpf.entry_unreadable`
    (data past the end of the file, decrypt/decompress failure, size different from the table of contents, resource
    not decompressing to system+graphics size), `keys.missing` (encrypted entry without `init`).

### `meta.to_xml`
Converts a binary META/PSO/RBF file (`.ymt`, `.ymap`, `.ytyp`, `.ymf`, `.pso`, `.rbf`, …) to CodeWalker XML.
- params: `{ "file": "C:\\…\\x.ymt" }` **or** `{ "path": "…\\update.rpf", "entry": "common/data/x.ymt" }`
- result: `{ "xml": "<?xml …", "format": "pso", "file_name": "x.ymt" }` — `format`: `meta`, `pso`, `rbf` for
  `.ymt/.ymap/.ytyp/.ymf`, otherwise the lowercase extension CodeWalker converted (`ynd`, `ytd`, `ydr`, `rel`, `pso`, …).
  The supported set is CodeWalker's `MetaXml.GetXml` (ymt ymf ymap ytyp pso cut rel ynd ynv ycd ybn ytd ydr ydd yft ypt
  yld yed ywr yvr ypdb yfd awc fxc mrf cache_y.dat heightmap*.dat). Texture-bearing formats are exported without
  writing DDS files.
- Hash names CodeWalker cannot resolve appear as `hash_XXXXXXXX` (names are resolved from CodeWalker's
  `strings.txt`, built-in META names, and names seen earlier in the same process).
- errors: `meta.unsupported` (not a convertible format), `meta.convert_failed`, plus the `rpf.*`/`keys.*` errors of
  `path` + `entry` sources.

### `meta.from_xml`
- params: `{ "xml": "<?xml …", "out": "C:\\…\\x.ymt" }` or `{ "xml_file": "C:\\…\\x.ymt.xml", "out": … }`,
  optional `format` and `assets_dir`.
  - Format, first match wins: `format` (`"meta"` = RSC META, `"pso"`, `"rbf"`); else the `xml_file` name as in
    CodeWalker (`x.ymt.pso.xml` → PSO, `x.ytd.xml` → YTD, `x.ymt.xml` → META); else the output name + `.xml`
    (`x.ymap` → META, `x.ytd` → YTD, `x.ydr` → YDR …). A `.ymt` that must be PSO therefore needs `format: "pso"`
    or a `.pso.xml` file name.
  - `assets_dir`: folder with the DDS (and other) files referenced by YTD/YDR/… XML. Default (CodeWalker
    convention): a folder named like the output without extension, next to `xml_file` (or next to `out`
    for inline `xml`): `C:\a\x.ytd.xml` → `C:\a\x\`.
- result: `{ "out": "…", "size": 1234 }`. errors: `meta.unsupported` (schema not supported / unknown output
  format), `meta.convert_failed` (message includes the XML problem), `rpf.write_refused`.

### `ytd.list`
- params: `{ "file": "C:\\…\\x.ytd" }` (or `path` + `entry` as in `meta.to_xml`)
- result: `{ "textures": [ { "name": "adder_badges", "width": 512, "height": 256, "format": "D3DFMT_DXT5", "mips": 10, "size": 174760 } ] }`

### `ytd.export`
- params: `{ "file": "…\\x.ytd", "texture": "adder_badges", "out": "C:\\tmp\\adder_badges.png", "mip": 0 }` (or `path` + `entry`)
- result: `{ "out": "…", "width": 512, "height": 256 }` — PNG, RGBA 8-bit, decoded from the DDS data;
  `width`/`height` are those of the exported mip. `texture` is matched case-insensitively.
- `mip` (default 0) must be `< mips` (`protocol.bad_params`). Decodable formats are CodeWalker `DDSIO`'s:
  DXT1/3/5, ATI1/2 (BC4/5), A8R8G8B8, X8R8G8B8, A8B8G8R8, A1R5G5B5, A8, L8. **BC7 is not decoded** → `ytd.decode_failed`.
- errors: `ytd.texture_not_found`, `ytd.decode_failed` (also: input is not a texture dictionary resource).

### `ydr.to_gltf`
Converts a drawable to binary glTF 2.0 (`.glb`) for the 3D preview (`react-three-fiber`).
- params: `{ "file": "…\\x.ydr", "out": "C:\\tmp\\x.glb", "lod": "high" }` (or `path` + `entry`);
  `lod`: `high` (default), `med`, `low`, `vlow`.
- result: `{ "out": "…", "meshes": 3, "vertices": 5120, "triangles": 8800 }`
- Geometry only: positions, normals, first UV set, indices; one glTF mesh per model, one primitive
  per geometry, one default material per shader. Textures are not embedded in v1.
- Axes: GTA is Z-up, glTF is Y-up; positions and normals are converted (`x, y, z` → `x, z, -y`).
  POSITION accessors carry `min`/`max`; indices are `UNSIGNED_SHORT`; one node per mesh in scene 0.
  Material names are the shader name (+ preset file name), e.g. `default (default.sps)`.
- errors: `ydr.no_geometry` (requested LOD absent/empty), `ydr.convert_failed` (not a drawable resource,
  or bad vertex/index data).

### `oiv.read`
Reads an OpenIV package (`.oiv`, a zip) without installing anything.
- params: `{ "file": "C:\\…\\mod.oiv" }`
- result:
```json
{ "assembly_version": "2.2", "target": "Five",
  "metadata": { "name": "…", "version": "1.0", "author": "…", "description": "…", "large_description": null, "license": null },
  "archives": [
    { "path": "update/update.rpf", "create_if_not_exist": false, "type": "RPF7",
      "ops": [ { "op": "add", "source": "visualsettings.dat", "target": "common/data/visualsettings.dat",
                 "package_path": "content/visualsettings.dat" },
               { "op": "delete", "target": "common/data/old.meta" },
               { "op": "xml", "target": "common/data/x.meta", "xml": "<replace …/>" } ],
      "archives": [] } ],
  "loose": [ { "op": "add", "source": "x.asi", "target": "x.asi", "package_path": "content/x.asi" } ],
  "files": ["assembly.xml", "content/visualsettings.dat", "content/x.asi"],
  "assembly_xml": "<?xml …" }
```
  - Nested `<archive>` inside an archive appear in `archives[].archives` with their path relative to the parent.
  - `xml` ops carry the raw inner XML of the edit (`InnerXml` of `<xml path=…>`); the mods session applies it.
  - Paths keep the package's spelling, with `\` turned into `/`.
  - `source` is as written in `assembly.xml`; in OpenIV packages it is relative to the package's `content/`
    folder. `package_path` is the zip entry actually found (`content/<source>` first, then `<source>`), or `null`.
  - `metadata.version` = `"<major>.<minor>"` plus `" <tag>"` when a tag is present (e.g. `"1.3 Beta"`).
    `author` = `<author><displayName>`. `license` reads `<licence>` (OpenIV's spelling) or `<license>`.
  - `target`: the `<package target=…>` attribute (`"Five"` for GTA V) or `null`.
  - Any other element in `<content>`/`<archive>` (e.g. text edits) is passed through as
    `{ "op": "<element name>", "target": <path attribute or text>, "xml": "<outer xml>" }`.
  - `files`: every zip entry except directories, `/`-separated.
- errors: `oiv.not_a_package` (not a zip), `oiv.no_assembly`, `oiv.bad_assembly`.

### `shutdown`
→ `{ "bye": true }`, then the process exits with code `0`.

## 4. Error codes

| code | meaning |
|---|---|
| `protocol.bad_json` | request line is not a JSON object with an `id` |
| `protocol.unknown_method` | `method` is not in §3 |
| `protocol.bad_params` | a required parameter is missing or has the wrong type |
| `io.not_found` | an input file does not exist |
| `io.error` | any other I/O failure (message has the OS text) |
| `keys.missing` | encrypted archive and `init` was not called (or failed) |
| `keys.load_failed` | `GTA5.exe` could not provide the keys |
| `rpf.bad_header` | not an RPF7 archive, or the table of contents cannot be read |
| `rpf.entry_not_found` | `entry` is not in the archive |
| `rpf.entry_is_dir` | `entry` is a directory where a file was expected |
| `rpf.dir_not_empty` | deleting a non-empty directory |
| `rpf.write_refused` | the file that would be written is inside the GTA folder (any writing method, not only `rpf.*`) |
| `rpf.entry_unreadable` | entry cannot be decrypted / decompressed (validate problem; also an error of extract and the converters) |
| `rpf.encryption_unsupported` | `rpf.create` with `"ng"` (CodeWalker cannot write NG encryption) |
| `meta.unsupported`, `meta.convert_failed` | META/PSO/RBF conversion |
| `ytd.texture_not_found`, `ytd.decode_failed` | textures |
| `ydr.no_geometry`, `ydr.convert_failed` | models |
| `oiv.not_a_package`, `oiv.no_assembly`, `oiv.bad_assembly` | OIV packages |
| `internal` | unexpected exception (message has the exception type and text) |

The Rust client maps these to `ErrorPayload` codes `files.sidecar.<code>` (e.g. `files.sidecar.rpf.entry_not_found`)
and adds its own: `files.sidecar_missing` (exe not found), `files.sidecar_protocol` (version mismatch),
`files.sidecar_exited`, `files.sidecar_timeout`.

## 5. Versioning rules
- Adding a method, an optional parameter, or a result field = **no** protocol bump (clients ignore unknown fields).
- Removing/renaming anything, changing a meaning or a default = protocol bump (`hello.protocol` + this document + the Rust constant `PROTOCOL`).

## 6. Example session
```
→ (spawn)                      ← {"type":"hello","protocol":1,"version":"0.1.0","codewalker":"485d56bec002","pid":9120}
→ {"id":1,"method":"init","params":{"gta_path":"C:\\GTA"}}
                               ← {"id":1,"ok":true,"result":{"keys_loaded":true,"from_cache":true,"elapsed_ms":12}}
→ {"id":2,"method":"rpf.extract","params":{"path":"C:\\GTA\\update\\update.rpf","entry":"common/data/visualsettings.dat","out":"C:\\Temp\\vs.dat"}}
                               ← {"id":2,"ok":true,"result":{"out":"C:\\Temp\\vs.dat","size":31720,"kind":"file"}}
   (60 s without requests)     ← (process exits, code 0)
```

## 7. Using it from Rust (other sections)
`l911-files` owns the process. Other sections call it through the files plugin's public Rust API
(`l911_files::sidecar::Sidecar`, a cheap-to-clone handle that spawns on demand, sends `init` with the
GTA path from core, serialises requests and respawns after an idle exit):
```rust
let sc = l911_files::sidecar::Sidecar::from_app(&app);      // or Sidecar::new(SidecarConfig { .. })
let v: serde_json::Value = sc.call("rpf.list", serde_json::json!({ "path": p })).await?;
```
Paths of the executable, in order: env `L911_GTAFORMATS`; next to the app executable
(`gtaformats.exe`, where Tauri `bundle.externalBin` puts it); dev build
`sidecars/gtaformats/src/bin/<Config>/net10.0-windows/gtaformats.exe`.
