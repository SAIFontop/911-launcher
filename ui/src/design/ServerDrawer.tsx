import { Play } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { ServerSummary } from "@/lib/models";
import { displayName, pingLevel } from "@/lib/format";
import { Button } from "./Button";
import { cn } from "./cn";
import { Drawer } from "./Overlays";
import { ServerArt } from "./ServerArt";
import { LiveDot, SectionLabel, Tag } from "./Tag";

interface ServerDrawerProps {
  entry: ServerSummary | null;
  open: boolean;
  onOpenChange(open: boolean): void;
  onPlay?: () => void;
}

function Row({ label, children, mono }: { label: ReactNode; children: ReactNode; mono?: boolean }) {
  return (
    <div className="flex h-9 items-center justify-between gap-4 border-b border-line last:border-b-0">
      <span className="text-body text-text-2">{label}</span>
      <span className={cn("truncate text-body text-text", mono && "font-mono tnum")}>{children}</span>
    </div>
  );
}

/** Details drawer for a server: everything about it, plus PLAY (DESIGN.md §9). */
export function ServerDrawer({ entry, open, onOpenChange, onPlay }: ServerDrawerProps) {
  const { t } = useTranslation();
  if (!entry) return null;
  const s = entry.server;
  const lvl = pingLevel(entry.ping_ms);
  return (
    <Drawer
      open={open}
      onOpenChange={onOpenChange}
      closeLabel={t("common.close")}
      title={displayName(s)}
      description={s.description ?? undefined}
      header={
        <div className="relative h-40 shrink-0">
          <ServerArt seed={s.key} color={entry.color} bannerUrl={s.banner_url} />
          <div className="absolute inset-0 bg-linear-to-t from-glass-strong to-transparent" />
        </div>
      }
      footer={
        <>
          <Button variant="primary" size="lg" icon={<Play className="fill-current" />} onClick={onPlay} className="flex-1 font-display tracking-[0.08em] uppercase">
            {t("play.button.play")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-6">
        <div className="flex flex-wrap gap-2">
          {s.tags.map((tag) => (
            <Tag key={tag}>{tag}</Tag>
          ))}
        </div>
        <div className="flex flex-col gap-2">
          <SectionLabel>{t("server.overview")}</SectionLabel>
          <div className="flex flex-col">
            <Row label={t("server.players")} mono>
              <span className="inline-flex items-center gap-2">
                <LiveDot />
                {s.clients} / {s.max_clients}
              </span>
            </Row>
            <Row label={t("server.ping")} mono>
              <span className={lvl === "ok" ? "text-ok" : lvl === "warn" ? "text-warn" : lvl === "danger" ? "text-danger" : ""}>
                {entry.ping_ms == null ? "—" : t("play.ping", { ms: entry.ping_ms })}
              </span>
            </Row>
            <Row label={t("server.framework")}>{s.framework}</Row>
            <Row label={t("server.build")} mono>
              {s.enforce_build ?? "—"}
            </Row>
            <Row label={t("server.pureLevel")} mono>
              {s.pure_level ?? "—"}
            </Row>
            <Row label={t("server.onesync")}>{s.onesync ? t("common.on") : t("common.off")}</Row>
          </div>
        </div>
        <div className="flex flex-col gap-2">
          <SectionLabel>{t("server.connection")}</SectionLabel>
          <div className="flex flex-col">
            <Row label={t("server.address")} mono>
              {s.endpoint?.address ?? "—"}
            </Row>
            <Row label={t("server.endpointKind")}>{s.endpoint ? t(`server.kind.${s.endpoint.kind}`) : "—"}</Row>
            <Row label={t("server.country")} mono>
              {s.country ?? "—"}
            </Row>
            <Row label={t("server.resources")} mono>
              {s.resources.length}
            </Row>
          </div>
        </div>
      </div>
    </Drawer>
  );
}
