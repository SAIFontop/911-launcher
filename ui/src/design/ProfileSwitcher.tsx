import { Camera, ChevronDown, Gamepad2, Gauge, SlidersHorizontal } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { Profile, ProfileKind } from "@/lib/models";
import { cn } from "./cn";
import { Menu, MenuContent, MenuLabel, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "./Overlays";

export const PROFILE_ICON: Record<ProfileKind, typeof Gauge> = {
  Performance: Gauge,
  Play: Gamepad2,
  Photo: Camera,
  Custom: SlidersHorizontal,
};

export function useProfileName() {
  const { t } = useTranslation();
  return (p: Profile) => (p.builtin ? t(`profiles.builtin.${p.id}`, { defaultValue: p.name }) : p.name);
}

interface ProfileSwitcherProps {
  profiles: Profile[];
  value: string | null;
  onValueChange(id: string): void;
  disabled?: boolean;
}

/** "Profile: Cinematic ▾" (DESIGN.md §8). */
export function ProfileSwitcher({ profiles, value, onValueChange, disabled }: ProfileSwitcherProps) {
  const { t } = useTranslation();
  const name = useProfileName();
  const current = profiles.find((p) => p.id === value) ?? profiles[0];
  const Icon = current ? PROFILE_ICON[current.kind] : Gauge;
  return (
    <Menu>
      <MenuTrigger asChild disabled={disabled}>
        <button
          type="button"
          className={cn(
            "group flex h-10 cursor-pointer items-center gap-2 rounded-md px-3 text-body",
            "transition-colors duration-(--dur-fast) ease-launch hover:bg-hover data-[state=open]:bg-hover",
            "disabled:pointer-events-none disabled:opacity-40",
          )}
        >
          <Icon className="size-[18px] text-text-2" strokeWidth={1.75} />
          <span className="text-text-2">{t("play.profile")}</span>
          <span className="font-semibold text-text">{current ? name(current) : "—"}</span>
          <ChevronDown
            className="size-4 text-text-3 transition-transform duration-(--dur-base) group-data-[state=open]:rotate-180"
            strokeWidth={1.75}
          />
        </button>
      </MenuTrigger>
      <MenuContent>
        <MenuLabel>{t("play.profiles")}</MenuLabel>
        <MenuRadioGroup value={current?.id ?? ""} onValueChange={onValueChange}>
          {profiles.map((p) => {
            const I = PROFILE_ICON[p.kind];
            return (
              <MenuRadioItem
                key={p.id}
                value={p.id}
                icon={<I strokeWidth={1.75} />}
                hint={p.mods.length > 0 ? t("play.modsCount", { count: p.mods.length }) : undefined}
              >
                {name(p)}
              </MenuRadioItem>
            );
          })}
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
}
