import { Crosshair, GitMerge, Layers, Package, Palette, UserCog } from "lucide-react";
import { useEffect, useState } from "react";
import { useSelectedServer } from "@/app/useSelectedServer";
import { PageHeader, StatusPill, TabPanel, Tabs } from "@/design";
import { modsApi } from "./api";
import { ConflictsTab } from "./ConflictsTab";
import { GraphicsTab } from "./GraphicsTab";
import { hashParam, useResource } from "./hooks";
import { useModsT } from "./i18n";
import { InstalledTab } from "./InstalledTab";
import { ProfilesTab } from "./ProfilesTab";
import { WeaponsTab } from "./WeaponsTab";

type Tab = "installed" | "conflicts" | "profiles" | "weapons" | "graphics";
const TABS: Tab[] = ["installed", "conflicts", "profiles", "weapons", "graphics"];

/** Mods (DESIGN.md §9, SYSTEM.md 2.3): drop zone + mod cards, conflicts, profiles, editors. */
export function ModsPage() {
  const { tm } = useModsT();
  const { entry } = useSelectedServer();
  const initial = hashParam("tab") as Tab | null;
  const [tab, setTab] = useState<Tab>(initial && TABS.includes(initial) ? initial : "installed");
  const [review, setReview] = useState(() => hashParam("fix") === "mods.review");
  const status = useResource(() => modsApi().status(), [], true);

  // `?fix=mods.review` from the crash report: open the list with the review on top.
  useEffect(() => {
    const onHash = () => {
      if (hashParam("fix") === "mods.review") {
        setReview(true);
        setTab("installed");
      }
    };
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  const s = status.data;
  const icons: Record<Tab, React.ReactNode> = {
    installed: <Package />,
    conflicts: <GitMerge />,
    profiles: <UserCog />,
    weapons: <Crosshair />,
    graphics: <Palette />,
  };
  const conflictCount = s?.conflicts ?? 0;
  function label(t: Tab) {
    if (t !== "conflicts" || conflictCount === 0) return tm(`tabs.${t}`);
    return (
      <span className="flex items-center gap-2">
        {tm("tabs.conflicts")}
        <span className="rounded-sm bg-warn/15 px-1.5 font-mono text-small text-warn tnum">{conflictCount}</span>
      </span>
    );
  }

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <PageHeader
        icon={<Layers />}
        title={tm("title")}
        description={tm("description")}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
        tools={
          s && (
            <div className="flex items-center gap-3">
              {s.game_running && <StatusPill tone="warn">{tm("status.gameRunning")}</StatusPill>}
              {!s.fivem_found && <StatusPill tone="danger">{tm("status.noFivem")}</StatusPill>}
              {s.fivem_found && !s.gta_found && <StatusPill tone="warn">{tm("status.noGta")}</StatusPill>}
              {!s.sidecar && <StatusPill tone="warn">{tm("status.noSidecar")}</StatusPill>}
              <StatusPill tone="ok">{tm("status.summary", { enabled: s.enabled, installed: s.installed })}</StatusPill>
              {s.client_pure_level != null && <StatusPill tone="blue">{tm("status.client", { level: s.client_pure_level })}</StatusPill>}
            </div>
          )
        }
      />
      <div className="flex flex-1 flex-col gap-5 px-10 pt-5 pb-10">
        <Tabs value={tab} onValueChange={(v) => setTab(v as Tab)} items={TABS.map((t) => ({ value: t, label: label(t), icon: icons[t] }))}>
          <TabPanel value="installed" className="pt-5 outline-none">
            <InstalledTab review={review} onReviewDone={() => setReview(false)} />
          </TabPanel>
          <TabPanel value="conflicts" className="pt-5 outline-none">
            <ConflictsTab />
          </TabPanel>
          <TabPanel value="profiles" className="pt-5 outline-none">
            <ProfilesTab />
          </TabPanel>
          <TabPanel value="weapons" className="pt-5 outline-none">
            <WeaponsTab />
          </TabPanel>
          <TabPanel value="graphics" className="pt-5 outline-none">
            <GraphicsTab />
          </TabPanel>
        </Tabs>
      </div>
    </div>
  );
}
