import { useEffect, useRef, useState } from "react";
import type * as M from "monaco-editor";
import { Skeleton } from "@/design";
import type { Issue } from "./ipc.gen";
import { EDITOR_OPTIONS, loadMonaco, type Monaco } from "./monaco";

/** One Monaco model per tab, kept across tab switches (undo history, cursor). */
const models = new Map<string, { model: M.editor.ITextModel; base: string; view?: M.editor.ICodeEditorViewState | null }>();

export function disposeModel(id: string) {
  models.get(id)?.model.dispose();
  models.delete(id);
}

/** Current buffer of a tab, if it has a model. */
export const bufferOf = (id: string) => models.get(id)?.model.getValue();

function modelFor(monaco: Monaco, id: string, text: string, language: string) {
  let m = models.get(id);
  if (!m || m.model.isDisposed()) {
    const model = monaco.editor.createModel(text, language, monaco.Uri.parse(`l911:///${encodeURIComponent(id)}`));
    m = { model, base: text };
    models.set(id, m);
  }
  return m;
}

const SEVERITY = (monaco: Monaco, s: Issue["severity"]) =>
  s === "error" ? monaco.MarkerSeverity.Error : s === "warning" ? monaco.MarkerSeverity.Warning : monaco.MarkerSeverity.Info;

interface CodeEditorProps {
  id: string;
  /** Text on disk (last read or saved). A new value replaces the buffer unless the user has unsaved edits. */
  text: string;
  language: string;
  readOnly: boolean;
  issues: Issue[];
  onChange(text: string, dirty: boolean): void;
  onSave(): void;
  reveal?: { line: number; column: number; n: number } | null;
}

export function CodeEditor({ id, text, language, readOnly, issues, onChange, onSave, reveal }: CodeEditorProps) {
  const host = useRef<HTMLDivElement>(null);
  const [monaco, setMonaco] = useState<Monaco | null>(null);
  const editor = useRef<M.editor.IStandaloneCodeEditor | null>(null);
  const current = useRef(id);
  const cb = useRef({ onChange, onSave });
  cb.current = { onChange, onSave };

  useEffect(() => {
    let alive = true;
    void loadMonaco().then((m) => alive && setMonaco(m));
    return () => {
      alive = false;
    };
  }, []);

  // Create the editor once Monaco is there.
  useEffect(() => {
    if (!monaco || !host.current) return;
    const ed = monaco.editor.create(host.current, { ...EDITOR_OPTIONS, model: null });
    editor.current = ed;
    ed.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, () => cb.current.onSave());
    const sub = ed.onDidChangeModelContent(() => {
      const m = models.get(current.current);
      if (!m) return;
      const v = m.model.getValue();
      cb.current.onChange(v, v !== m.base);
    });
    return () => {
      const m = models.get(current.current);
      if (m) m.view = ed.saveViewState();
      sub.dispose();
      ed.dispose();
      editor.current = null;
    };
  }, [monaco]);

  // Switch model when the tab changes.
  useEffect(() => {
    const ed = editor.current;
    if (!monaco || !ed) return;
    const prev = models.get(current.current);
    if (prev && current.current !== id) prev.view = ed.saveViewState();
    current.current = id;
    const m = modelFor(monaco, id, text, language);
    if (ed.getModel() !== m.model) {
      ed.setModel(m.model);
      if (m.view) ed.restoreViewState(m.view);
    }
    ed.focus();
    // text/language changes are handled by the effects below.
  }, [monaco, id]);

  // New text from disk (save, reload, restore).
  useEffect(() => {
    if (!monaco) return;
    const m = models.get(id);
    if (!m || m.base === text) return;
    const clean = m.model.getValue() === m.base;
    m.base = text;
    if (clean && m.model.getValue() !== text) {
      m.model.pushEditOperations([], [{ range: m.model.getFullModelRange(), text }], () => null);
    }
    const v = m.model.getValue();
    cb.current.onChange(v, v !== m.base);
  }, [monaco, id, text]);

  useEffect(() => {
    const m = models.get(id);
    if (monaco && m) monaco.editor.setModelLanguage(m.model, language);
  }, [monaco, id, language]);

  useEffect(() => {
    editor.current?.updateOptions({ readOnly, domReadOnly: readOnly });
  }, [monaco, readOnly]);

  useEffect(() => {
    const m = models.get(id);
    if (!monaco || !m) return;
    monaco.editor.setModelMarkers(
      m.model,
      "l911",
      issues.map((i) => ({
        severity: SEVERITY(monaco, i.severity),
        message: i.message,
        code: i.code,
        startLineNumber: i.line,
        startColumn: i.column,
        endLineNumber: i.line,
        endColumn: i.end_column ?? m.model.getLineMaxColumn(Math.min(Math.max(i.line, 1), m.model.getLineCount())),
      })),
    );
  }, [monaco, id, issues]);

  useEffect(() => {
    const ed = editor.current;
    if (!ed || !reveal) return;
    ed.revealLineInCenter(reveal.line);
    ed.setPosition({ lineNumber: reveal.line, column: reveal.column });
    ed.focus();
  }, [reveal]);

  return (
    <div className="relative min-h-0 flex-1">
      <div ref={host} dir="ltr" className="absolute inset-0" data-testid="code-editor" />
      {!monaco && (
        <div className="absolute inset-0 flex flex-col gap-3 p-5">
          {[72, 54, 88, 40, 66, 58, 80].map((w, i) => (
            <div key={i} style={{ width: `${w}%` }}>
              <Skeleton className="h-3.5" rounded="sm" />
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
