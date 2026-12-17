import { FolderOpen, ShieldAlert } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, Dialog, Toggle, toast } from "@/design";
import { useExportCrash } from "./hooks";
import type { CrashReport, ExportResult } from "./ipc.gen";
import { crashSource } from "./source";
import { useCrashT } from "./strings";

/** Export zip (report + log tail + dump summary). The full dump only by explicit opt-in, with a warning. */
export function ExportDialog({ open, onOpenChange, report }: { open: boolean; onOpenChange(o: boolean): void; report: CrashReport }) {
  const { ct } = useCrashT();
  const [includeDump, setIncludeDump] = useState(false);
  const [done, setDone] = useState<ExportResult | null>(null);
  const exp = useExportCrash();

  useEffect(() => {
    if (open) {
      setIncludeDump(false);
      setDone(null);
    }
  }, [open]);

  const fileName = done?.path.split(/[\\/]/).pop() ?? "";

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      width={480}
      closeLabel={ct("report.close")}
      title={done ? ct("exportDialog.done") : ct("exportDialog.title")}
      description={done ? undefined : ct("exportDialog.line")}
      footer={
        done ? (
          <Button variant="secondary" icon={<FolderOpen />} onClick={() => void crashSource.revealExport(done.path)}>
            {ct("exportDialog.show")}
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={() => onOpenChange(false)}>
              {ct("exportDialog.cancel")}
            </Button>
            <Button
              variant="secondary"
              disabled={exp.isPending}
              data-testid="export-confirm"
              onClick={() =>
                exp.mutate(
                  { id: report.id, includeDump },
                  {
                    onSuccess: (res) => setDone(res),
                    onError: (e) => toast({ tone: "danger", title: ct("exportDialog.failed"), description: String(e) }),
                  },
                )
              }
            >
              {ct("exportDialog.confirm")}
            </Button>
          </>
        )
      }
    >
      {done ? (
        <span className="font-mono text-small break-all text-text-2" dir="ltr">
          {fileName}
        </span>
      ) : (
        <div className="flex flex-col gap-3">
          <label className="flex items-center gap-3">
            <Toggle
              checked={includeDump}
              onCheckedChange={setIncludeDump}
              disabled={!report.dump_exists}
              label={ct("exportDialog.includeDump")}
            />
            <span className="text-body text-text">{ct("exportDialog.includeDump")}</span>
          </label>
          {!report.dump_exists && <span className="text-small text-text-3">{ct("exportDialog.noDump")}</span>}
          {includeDump && (
            <div className="flex gap-3 rounded-md border border-danger/40 bg-danger/10 px-3 py-2.5" role="alert">
              <ShieldAlert className="mt-0.5 size-4 shrink-0 text-danger" />
              <span className="text-small text-text">{ct("exportDialog.dumpWarning")}</span>
            </div>
          )}
        </div>
      )}
    </Dialog>
  );
}
