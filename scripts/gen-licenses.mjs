#!/usr/bin/env node
// Third-party licence list for the About screen, generated at build time (scripts/package.ps1).
//
//   node scripts/gen-licenses.mjs [--variant full|distributable] [--out target/package/licenses]
//
// Writes:
//   third-party.json           { generated, packages: [{ name, version, license, ecosystem, repository }] }
//                              read by `app_licenses` (src-tauri/src/about.rs) → About screen
//   THIRD-PARTY-NOTICES.txt    every package's own LICENSE / NOTICE / COPYING text (what MIT, BSD and
//                              Apache-2.0 ask to ship with the binary)
//
// Sources:
//   rust    `cargo metadata` for x86_64-pc-windows-msvc, normal dependencies reachable from the shipped
//           binaries (launcher-911, l911-helper); workspace crates themselves are left out.
//   npm     `pnpm --dir ui licenses list --prod` (what ends up in the bundled UI).
//   dotnet  gtaformats' NuGet graph (full build only): the .NET runtime it carries (self-contained)
//           and SharpDX via CodeWalker.Core. Fixed list, checked against obj/project.assets.json.
// CodeWalker, PresentMon and DB-IP have their own attribution cards on the About screen.
import { execFileSync, execSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const arg = (name, def) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 && args[i + 1] ? args[i + 1] : def;
};
const variant = arg("variant", "full");
if (!["full", "distributable"].includes(variant)) throw new Error(`unknown variant ${variant}`);
const outDir = resolve(ROOT, arg("out", "target/package/licenses"));
const TARGET = "x86_64-pc-windows-msvc";
const SHIPPED_ROOTS = ["launcher-911", "l911-helper"];
const OPTS = { cwd: ROOT, encoding: "utf8", maxBuffer: 256 * 1024 * 1024 };
// pnpm is a .cmd shim on Windows (needs a shell); its arguments here are fixed literals.
const run = (cmd, argv) => (cmd === "pnpm" ? execSync(["pnpm", ...argv].join(" "), OPTS) : execFileSync(cmd, argv, OPTS));

const LICENSE_FILE = /^(licen[cs]e|copying|notice|unlicense)([-_.].*)?$/i;
function licenseTexts(dir) {
  if (!dir || !existsSync(dir)) return [];
  return readdirSync(dir)
    .filter((f) => LICENSE_FILE.test(f) && statSync(join(dir, f)).isFile())
    .sort()
    .map((f) => ({ file: f, text: readFileSync(join(dir, f), "utf8").replace(/\r\n/g, "\n").trim() }));
}

// ---- rust -------------------------------------------------------------------------------------
function rustPackages() {
  const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET]));
  const byId = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const members = new Set(meta.workspace_members);
  const seen = new Set();
  const stack = meta.packages.filter((p) => SHIPPED_ROOTS.includes(p.name) && members.has(p.id)).map((p) => p.id);
  if (stack.length !== SHIPPED_ROOTS.length) throw new Error("shipped crates not found in cargo metadata");
  while (stack.length) {
    const id = stack.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id)?.deps ?? []) {
      // normal (kind null) only: build scripts, proc-macros' build deps and dev-deps are not shipped.
      if (dep.dep_kinds.some((k) => k.kind === null)) stack.push(dep.pkg);
    }
  }
  return [...seen]
    .filter((id) => !members.has(id))
    .map((id) => byId.get(id))
    .map((p) => ({
      name: p.name,
      version: p.version,
      license: p.license ?? (p.license_file ? `see ${p.license_file}` : "UNKNOWN"),
      ecosystem: "rust",
      repository: p.repository ?? p.homepage ?? null,
      _dir: dirname(p.manifest_path),
    }));
}

// ---- npm --------------------------------------------------------------------------------------
function npmPackages() {
  const grouped = JSON.parse(run("pnpm", ["--dir", "ui", "licenses", "list", "--prod", "--json"]));
  const out = [];
  for (const [license, pkgs] of Object.entries(grouped)) {
    for (const p of pkgs) {
      p.versions.forEach((version, i) =>
        out.push({
          name: p.name,
          version,
          license: license.replace(/^\((.*)\)$/, "$1"),
          ecosystem: "npm",
          repository: p.homepage ?? null,
          _dir: p.paths?.[i] ?? p.paths?.[0],
        }),
      );
    }
  }
  return out;
}

// ---- dotnet (gtaformats, full build only) ----------------------------------------------------
const MIT_DOTNET = `The MIT License (MIT)

Copyright (c) .NET Foundation and Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

function dotnetPackages() {
  if (variant !== "full") return [];
  const assets = join(ROOT, "sidecars/gtaformats/src/obj/project.assets.json");
  const nugetLibs = existsSync(assets) ? Object.keys(JSON.parse(readFileSync(assets, "utf8")).libraries ?? {}) : [];
  const nugetRoot = process.env.NUGET_PACKAGES ?? join(process.env.USERPROFILE ?? "", ".nuget", "packages");
  const pkgs = nugetLibs
    .map((k) => k.split("/"))
    .filter(([name]) => /^SharpDX/i.test(name))
    .map(([name, version]) => {
      const dir = join(nugetRoot, name.toLowerCase(), version);
      return { name, version, license: "MIT", ecosystem: "dotnet", repository: "https://github.com/sharpdx/SharpDX", _dir: dir };
    });
  const runtime = run("dotnet", ["--list-runtimes"])
    .split(/\r?\n/)
    .map((l) => l.match(/^Microsoft\.NETCore\.App (10\.\S+)/)?.[1])
    .filter(Boolean)
    .pop();
  pkgs.push({
    name: ".NET Runtime (Microsoft.NETCore.App)",
    version: runtime ?? "10",
    license: "MIT",
    ecosystem: "dotnet",
    repository: "https://github.com/dotnet/runtime",
    _text: [{ file: "LICENSE.TXT", text: MIT_DOTNET }],
  });
  return pkgs;
}

// ---- write ------------------------------------------------------------------------------------
const all = [...rustPackages(), ...npmPackages(), ...dotnetPackages()];
const key = (p) => `${p.ecosystem}\u0000${p.name.toLowerCase()}\u0000${p.version}`;
const uniq = [...new Map(all.map((p) => [key(p), p])).values()].sort((a, b) => key(a).localeCompare(key(b)));

const today = new Date().toISOString().slice(0, 10);
const packages = uniq.map(({ _dir, _text, ...p }) => p);
mkdirSync(outDir, { recursive: true });
writeFileSync(join(outDir, "third-party.json"), JSON.stringify({ generated: today, packages }, null, 1) + "\n");

const rule = "=".repeat(78);
let notices = `911 Launcher — third-party notices (${variant} build, generated ${today})\n`;
notices += `Each package below is distributed under its own licence; its licence files follow its header.\n`;
let missing = 0;
for (const p of uniq) {
  const texts = p._text ?? licenseTexts(p._dir);
  notices += `\n${rule}\n${p.name} ${p.version} (${p.ecosystem})\nLicence: ${p.license}\n${p.repository ? `Source: ${p.repository}\n` : ""}${rule}\n`;
  if (texts.length === 0) {
    missing++;
    notices += `\n(no licence file in the package; licence as declared above)\n`;
  }
  for (const t of texts) notices += `\n--- ${t.file} ---\n${t.text}\n`;
}
writeFileSync(join(outDir, "THIRD-PARTY-NOTICES.txt"), notices);

const count = (eco) => packages.filter((p) => p.ecosystem === eco).length;
const unknown = packages.filter((p) => p.license === "UNKNOWN").map((p) => `${p.name}@${p.version}`);
console.log(
  `licences: ${packages.length} packages (rust ${count("rust")}, npm ${count("npm")}, dotnet ${count("dotnet")}); ` +
    `${missing} without a licence file; unknown licence: ${unknown.length ? unknown.join(", ") : "none"}`,
);
console.log(`  -> ${join(outDir, "third-party.json")}`);
console.log(`  -> ${join(outDir, "THIRD-PARTY-NOTICES.txt")}`);
