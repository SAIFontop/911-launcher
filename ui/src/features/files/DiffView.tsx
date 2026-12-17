import { useEffect, useRef, useState } from "react";
import type * as M from "monaco-editor";
import { Skeleton } from "@/design";
import { EDITOR_OPTIONS, loadMonaco, type Monaco } from "./monaco";

/** Side-by-side, read-only diff: backup (left) against the file now (right). */
export function DiffView({ before, after, language }: { before: string; after: string; language: string }) {
  const host = useRef<HTMLDivElement>(null);
  const [monaco, setMonaco] = useState<Monaco | null>(null);
  const editor = useRef<M.editor.IStandaloneDiffEditor | null>(null);

  useEffect(() => {
    let alive = true;
    void loadMonaco().then((m) => alive && setMonaco(m));
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    if (!monaco || !host.current) return;
    const ed = monaco.editor.createDiffEditor(host.current, {
      ...EDITOR_OPTIONS,
      readOnly: true,
      originalEditable: false,
      renderSideBySide: true,
      useInlineViewWhenSpaceIsLimited: false,
      renderOverviewRuler: true,
      minimap: { enabled: false },
      hideUnchangedRegions: { enabled: true, contextLineCount: 3, minimumLineCount: 6, revealLineCount: 10 },
      diffAlgorithm: "advanced",
      wordWrap: "on",
      diffWordWrap: "on",
    });
    editor.current = ed;
    return () => {
      const m = ed.getModel();
      ed.dispose();
      m?.original.dispose();
      m?.modified.dispose();
      editor.current = null;
    };
  }, [monaco]);

  useEffect(() => {
    const ed = editor.current;
    if (!monaco || !ed) return;
    const old = ed.getModel();
    ed.setModel({ original: monaco.editor.createModel(before, language), modified: monaco.editor.createModel(after, language) });
    old?.original.dispose();
    old?.modified.dispose();
  }, [monaco, before, after, language]);

  return (
    <div className="relative min-h-0 flex-1">
      <div ref={host} dir="ltr" className="absolute inset-0" data-testid="diff-editor" />
      {!monaco && (
        <div className="absolute inset-0 grid grid-cols-2 gap-6 p-5">
          <Skeleton className="h-full" />
          <Skeleton className="h-full" />
        </div>
      )}
    </div>
  );
}
