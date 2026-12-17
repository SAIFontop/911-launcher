import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";

/**
 * DESIGN.md §11: no UI text in code. Flags JSX text nodes and user-facing
 * string props that contain words. Key names (Esc, Ctrl, K) are allowed.
 */
const ALLOWED = new Set(["Esc", "Ctrl", "K"]);
const SRC = join(__dirname, "..");

function files(dir = SRC): string[] {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return files(p);
    return f.endsWith(".tsx") && !f.endsWith(".test.tsx") ? [p] : [];
  });
}

describe("no hard-coded UI strings", () => {
  it("has no literal words in JSX text or user-facing props", () => {
    const hits: string[] = [];
    for (const file of files()) {
      const text = readFileSync(file, "utf8");
      // JSX text between tags: >Some words<
      for (const m of text.matchAll(/>\s*([A-Za-z؀-ۿ][^<>{}\n]*?)\s*</g)) {
        const word = m[1].trim();
        if (!ALLOWED.has(word)) hits.push(`${relative(SRC, file)}: >${word}<`);
      }
      // String props shown to users
      for (const m of text.matchAll(/\b(placeholder|title|aria-label|label|alt|content)="([^"]*[A-Za-z؀-ۿ][^"]*)"/g)) {
        hits.push(`${relative(SRC, file)}: ${m[1]}="${m[2]}"`);
      }
    }
    expect(hits).toEqual([]);
  });
});
