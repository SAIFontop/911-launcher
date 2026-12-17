import type { DataSource } from "../../lib/data/source";
import type { Profile } from "../../lib/models";
import { modsApi } from "./api";

/**
 * Real profiles for the Play profile picker (owned by the mods session): built-ins
 * (performance, balanced, cinematic, auto) + user profiles, from `plugin:l911-mods|profiles`
 * (browser: the mods mock).
 */
export const profilesSource: DataSource["profiles"] | null = {
  async list(): Promise<Profile[]> {
    const list = await modsApi().profiles();
    return list.map((p) => ({
      id: p.id ?? "",
      name: p.name ?? "",
      kind: p.kind ?? "Custom",
      mods: p.mods ?? [],
      settings_overrides: p.settings_overrides ?? [],
      visual_overrides: p.visual_overrides ?? [],
      builtin: p.builtin ?? false,
    }));
  },
};
