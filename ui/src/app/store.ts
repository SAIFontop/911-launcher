import { create } from "zustand";
import { persist } from "zustand/middleware";

export type Language = "en" | "ar";
export type Accent = "siren" | "blue" | "amber" | "mint" | "family";
export const ACCENTS: Accent[] = ["siren", "blue", "amber", "mint", "family"];
export type SoundEvent = "launch" | "started" | "failed" | "notify";
export const SOUND_EVENTS: SoundEvent[] = ["launch", "started", "failed", "notify"];

export interface SoundPrefs {
  enabled: boolean;
  /** 0–100 */
  volume: number;
  events: Record<SoundEvent, boolean>;
}

interface Preferences {
  language: Language;
  accent: Accent;
  /** Server shown on Play; also the art behind every page header. */
  selectedServerKey: string | null;
  /** Per-server profile choice (mirrors favorites.profile_id). */
  profileByServer: Record<string, string>;
  sounds: SoundPrefs;
  /** Toast when the background update check finds a newer version. */
  autoUpdateCheck: boolean;
  setSounds(patch: Partial<Omit<SoundPrefs, "events">> & { events?: Partial<Record<SoundEvent, boolean>> }): void;
  setAutoUpdateCheck(on: boolean): void;
  setLanguage(l: Language): void;
  setAccent(a: Accent): void;
  selectServer(key: string): void;
  setProfile(serverKey: string, profileId: string): void;
}

export const usePrefs = create<Preferences>()(
  persist(
    (set) => ({
      language: "en",
      accent: "siren",
      selectedServerKey: null,
      profileByServer: {},
      sounds: { enabled: true, volume: 60, events: { launch: true, started: true, failed: true, notify: true } },
      autoUpdateCheck: true,
      setSounds: ({ events, ...rest }) =>
        set((s) => ({ sounds: { ...s.sounds, ...rest, events: { ...s.sounds.events, ...events } } })),
      setAutoUpdateCheck: (autoUpdateCheck) => set({ autoUpdateCheck }),
      setLanguage: (language) => set({ language }),
      setAccent: (accent) => set({ accent }),
      selectServer: (selectedServerKey) => set({ selectedServerKey }),
      setProfile: (serverKey, profileId) =>
        set((s) => ({ profileByServer: { ...s.profileByServer, [serverKey]: profileId } })),
    }),
    { name: "l911.prefs", version: 1 },
  ),
);

interface UiState {
  paletteOpen: boolean;
  setPaletteOpen(open: boolean): void;
}

export const useUi = create<UiState>()((set) => ({
  paletteOpen: false,
  setPaletteOpen: (paletteOpen) => set({ paletteOpen }),
}));

export const useDir = () => usePrefs((s) => (s.language === "ar" ? "rtl" : "ltr"));
