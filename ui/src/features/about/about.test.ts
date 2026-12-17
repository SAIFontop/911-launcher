import { describe, expect, it } from "vitest";
import type { LicensedPackage } from "@/lib/ipc/core.gen";
import { component, gtaformatsUsable, MOCK_APP_INFO, MOCK_LICENSES } from "@/lib/build";
import en from "@/i18n/en.json";
import ar from "@/i18n/ar.json";
import { countBy, filterPackages, groupLicenses, normalizeLicense } from "./licenses";

const pkg = (name: string, license: string, ecosystem: LicensedPackage["ecosystem"] = "rust"): LicensedPackage => ({
  name,
  version: "1.0.0",
  license,
  ecosystem,
  repository: null,
});

describe("normalizeLicense", () => {
  it("spells one OR-choice one way", () => {
    for (const s of ["MIT OR Apache-2.0", "Apache-2.0 OR MIT", "MIT/Apache-2.0", "Apache-2.0 / MIT", "(MIT OR Apache-2.0)"]) {
      expect(normalizeLicense(s)).toBe("Apache-2.0 OR MIT");
    }
    expect(normalizeLicense("Unlicense/MIT")).toBe("MIT OR Unlicense");
  });

  it("keeps AND / WITH / nested expressions as declared", () => {
    expect(normalizeLicense("(MIT OR Apache-2.0) AND Unicode-3.0")).toBe("(MIT OR Apache-2.0) AND Unicode-3.0");
    expect(normalizeLicense("Apache-2.0 WITH LLVM-exception")).toBe("Apache-2.0 WITH LLVM-exception");
    expect(normalizeLicense("  MIT  ")).toBe("MIT");
  });
});

describe("groupLicenses", () => {
  it("counts by normalized licence, largest first, folds the tail", () => {
    const pkgs = [pkg("a", "MIT"), pkg("b", "MIT"), pkg("c", "MIT/Apache-2.0"), pkg("d", "Apache-2.0 OR MIT"), pkg("e", "MIT OR Apache-2.0"), pkg("f", "ISC"), pkg("g", "Zlib")];
    const { groups, other } = groupLicenses(pkgs, 2);
    expect(groups).toEqual([
      { license: "Apache-2.0 OR MIT", count: 3 },
      { license: "MIT", count: 2 },
    ]);
    expect(other).toBe(2);
  });
});

describe("filterPackages / countBy", () => {
  const pkgs = [pkg("serde", "MIT OR Apache-2.0"), pkg("react", "MIT", "npm"), pkg("SharpDX", "MIT", "dotnet")];
  it("filters by text and ecosystem", () => {
    expect(filterPackages(pkgs, "SER").map((p) => p.name)).toEqual(["serde"]);
    expect(filterPackages(pkgs, "apache").map((p) => p.name)).toEqual(["serde"]);
    expect(filterPackages(pkgs, "", "npm").map((p) => p.name)).toEqual(["react"]);
    expect(filterPackages(pkgs, "mit", "dotnet").map((p) => p.name)).toEqual(["SharpDX"]);
  });
  it("counts per ecosystem", () => {
    expect(countBy(pkgs)).toEqual({ rust: 1, npm: 1, dotnet: 1 });
    expect(countBy(MOCK_LICENSES.packages).rust).toBeGreaterThan(0);
  });
});

describe("build info", () => {
  it("knows when gtaformats can be used", () => {
    expect(gtaformatsUsable("present")).toBe(true);
    expect(gtaformatsUsable("user_supplied")).toBe(true);
    expect(gtaformatsUsable("excluded")).toBe(false);
    expect(gtaformatsUsable("missing")).toBe(false);
    expect(component(MOCK_APP_INFO, "presentmon")?.state).toBe("present");
  });

  it("has a label for every component state, update state and variant (en + ar)", () => {
    for (const dict of [en, ar]) {
      for (const s of ["present", "missing", "excluded", "user_supplied", "hash_mismatch"]) expect(dict.about.components.state).toHaveProperty(s);
      for (const s of ["idle", "up_to_date", "available", "unreachable", "error", "disabled"]) {
        expect(dict.about.update.state).toHaveProperty(s);
        expect(dict.about.update.line).toHaveProperty(s);
      }
      for (const v of ["full", "distributable"]) expect(dict.about.build.variant).toHaveProperty(v);
      for (const id of ["helper", "presentmon", "gtaformats"]) expect(dict.about.components).toHaveProperty(id);
    }
  });

  it("keeps DB-IP's required attribution wording in every language", () => {
    expect(en.about.credits.dbip.attribution).toBe("IP Geolocation by DB-IP");
    expect(ar.about.credits.dbip.attribution).toBe("IP Geolocation by DB-IP");
  });
});
