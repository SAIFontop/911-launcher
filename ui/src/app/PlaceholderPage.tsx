import { useNavigate } from "@tanstack/react-router";
import { Play } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button, EmptyState, PageHeader, Panel } from "@/design";
import { ALL_NAV, type SectionId } from "./nav";
import { useSelectedServer } from "./useSelectedServer";

/** Cinematic header + glass panel with an EmptyState. Used until a section's wave lands. */
export function PlaceholderPage({ section }: { section: Exclude<SectionId, "play" | "settings"> }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const { entry } = useSelectedServer();
  const nav = ALL_NAV.find((n) => n.id === section)!;
  const Icon = nav.icon;
  return (
    <div className="flex h-full flex-col overflow-y-auto">
      <PageHeader
        icon={<Icon />}
        title={t(`nav.${section}`)}
        description={t(`pages.${section}.description`)}
        art={entry ? { seed: entry.server.key, color: entry.color, bannerUrl: entry.server.banner_url } : null}
      />
      <div className="flex flex-1 flex-col px-10 pt-6 pb-10">
        <Panel className="flex flex-1 items-center justify-center">
          <EmptyState
            icon={<Icon />}
            title={t(`pages.${section}.emptyTitle`)}
            line={t(`pages.${section}.emptyLine`)}
            action={
              <Button variant="secondary" icon={<Play />} onClick={() => void navigate({ to: "/" })}>
                {t("pages.backToPlay")}
              </Button>
            }
          />
        </Panel>
      </div>
    </div>
  );
}
