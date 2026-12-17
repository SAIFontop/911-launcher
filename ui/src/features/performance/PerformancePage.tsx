import { Activity, Gauge, GitCompareArrows, Layers, SlidersHorizontal, Timer } from "lucide-react";
import { useEffect, useState } from "react";
import { useSelectedServer } from "@/app/useSelectedServer";
import { Button, PageHeader, TabPanel, Tabs } from "@/design";
import { perfApi } from "./api";
import { AutoTuneDrawer } from "./AutoTuneDrawer";
import { CompareTab } from "./CompareTab";
import { showError, useCaptureRefresh, useLive, useResource } from "./hooks";
import { usePerfT } from "./i18n";
import { LiveTab } from "./LiveTab";
import { TweaksTab } from "./TweaksTab";

type Tab = "live" | "compare" | "tweaks";

/** Performance (DESIGN.md §9): live frame time, before/after in large numbers, tweak toggles. */
export function PerformancePage() {
  const { tp } = usePerfT();
  const { entry } = useSelectedServer();
  const [tab, setTab] = useState<Tab>(() => (new URLSearchParams(location.hash.split("?")[1] ?? "").get("tab") as Tab) || "live");
  const [tuneOpen, setTuneOpen] = useState(false);
  const [overlay, setOverlay] = useState(false);
  const attach = useLive((s) => s.attach);
  const bench = useLive((s) => s.bench);
  const lastBenchmark = useLive((s) => s.lastBenchmark);
  const gpu = useResource(() => perfApi().gpuInfo());
  const settings = useResource(() => perfApi().settings());
  useCaptureRefresh();

  useEffect(() => attach(), [attach]);
  useEffect(() => {
    if (lastBenchmark != null) setTab("compare");
  }, [lastBenchmark]);

  const startBenchmark = () => {
    perfApi()
      .benchmarkStart(null)
      .then(() => setTab("compare"))
      .catch(showError);
  };

  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <PageHeader
        icon={<Gauge />}
        title={tp("title")}
        description={tp("description")}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
        tools={
          <>
            <Button
              variant="secondary"
              icon={<Layers />}
              onClick={() => perfApi().overlayToggle().then(setOverlay).catch(showError)}
            >
              {overlay ? tp("actions.overlayHide") : tp("actions.overlay")}
            </Button>
            <Button variant="primary" icon={<Timer />} disabled={bench != null} onClick={startBenchmark}>
              {tp("actions.benchmark")}
            </Button>
          </>
        }
      />
      <div className="flex flex-1 flex-col px-10 pt-2 pb-8">
        <Tabs
          value={tab}
          onValueChange={(v) => setTab(v as Tab)}
          items={[
            { value: "live", label: tp("tabs.live"), icon: <Activity /> },
            { value: "compare", label: tp("tabs.compare"), icon: <GitCompareArrows /> },
            { value: "tweaks", label: tp("tabs.tweaks"), icon: <SlidersHorizontal /> },
          ]}
        >
          <TabPanel value="live" className="pt-4 outline-none">
            <LiveTab gpu={gpu.data} settings={settings.data} />
          </TabPanel>
          <TabPanel value="compare" className="pt-4 outline-none">
            <CompareTab />
          </TabPanel>
          <TabPanel value="tweaks" className="pt-4 outline-none">
            <TweaksTab onAutoTune={() => setTuneOpen(true)} />
          </TabPanel>
        </Tabs>
      </div>
      <AutoTuneDrawer open={tuneOpen} onOpenChange={setTuneOpen} />
    </div>
  );
}
