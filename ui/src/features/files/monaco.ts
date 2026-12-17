// Monaco, bundled locally (no CDN). Loaded only when the Files section opens a document.
import type * as M from "monaco-editor";

export type Monaco = typeof M;

let loading: Promise<Monaco> | null = null;

export function loadMonaco(): Promise<Monaco> {
  loading ??= (async () => {
    const [monaco, editorWorker, jsonWorker, tsWorker] = await Promise.all([
      import("monaco-editor"),
      import("monaco-editor/editor/editor.worker?worker"),
      import("monaco-editor/language/json/json.worker?worker"),
      import("monaco-editor/language/typescript/ts.worker?worker"),
    ]);
    (self as unknown as { MonacoEnvironment: M.Environment }).MonacoEnvironment = {
      getWorker(_id: string, label: string) {
        if (label === "json") return new jsonWorker.default();
        if (label === "typescript" || label === "javascript") return new tsWorker.default();
        return new editorWorker.default();
      },
    };
    defineTheme(monaco);
    registerLanguages(monaco);
    return monaco;
  })();
  return loading;
}

export const THEME = "l911-night";

/** DESIGN.md §3 palette, tuned for long reading on the dark glass. */
function defineTheme(monaco: Monaco) {
  monaco.editor.defineTheme(THEME, {
    base: "vs-dark",
    inherit: true,
    rules: [
      { token: "", foreground: "D5D9E2" },
      { token: "comment", foreground: "5B6170", fontStyle: "italic" },
      { token: "tag", foreground: "6FA2FF" },
      { token: "metatag", foreground: "6FA2FF" },
      { token: "attribute.name", foreground: "9BA1AE" },
      { token: "attribute.value", foreground: "FF8FA6" },
      { token: "string", foreground: "FF8FA6" },
      { token: "number", foreground: "7DEDC0" },
      { token: "keyword", foreground: "FFC35C" },
      { token: "key", foreground: "8FB8FF" },
      { token: "type", foreground: "8FB8FF" },
      { token: "delimiter", foreground: "6B7180" },
    ],
    colors: {
      "editor.background": "#0B0D12",
      "editor.foreground": "#D5D9E2",
      "editorLineNumber.foreground": "#3A3F4B",
      "editorLineNumber.activeForeground": "#9BA1AE",
      "editor.lineHighlightBackground": "#FFFFFF08",
      "editor.lineHighlightBorder": "#00000000",
      "editor.selectionBackground": "#2F7BFF40",
      "editor.inactiveSelectionBackground": "#2F7BFF24",
      "editor.findMatchBackground": "#FFB02055",
      "editor.findMatchHighlightBackground": "#FFB02026",
      "editorCursor.foreground": "#FF2D55",
      "editorIndentGuide.background1": "#FFFFFF0A",
      "editorIndentGuide.activeBackground1": "#FFFFFF1F",
      "editorWhitespace.foreground": "#FFFFFF14",
      "editorBracketMatch.background": "#2F7BFF26",
      "editorBracketMatch.border": "#2F7BFF66",
      "editorError.foreground": "#FF4D4D",
      "editorWarning.foreground": "#FFB020",
      "editorInfo.foreground": "#2F7BFF",
      "editorGutter.background": "#0B0D12",
      "editorWidget.background": "#10121A",
      "editorWidget.border": "#FFFFFF1F",
      "editorHoverWidget.background": "#10121A",
      "editorHoverWidget.border": "#FFFFFF1F",
      "editorSuggestWidget.background": "#10121A",
      "input.background": "#07080B",
      "input.border": "#FFFFFF1F",
      "focusBorder": "#2F7BFF99",
      "scrollbar.shadow": "#00000000",
      "scrollbarSlider.background": "#FFFFFF1A",
      "scrollbarSlider.hoverBackground": "#FFFFFF2E",
      "scrollbarSlider.activeBackground": "#FFFFFF3D",
      "minimap.background": "#0B0D12",
      "minimapSlider.background": "#FFFFFF10",
      "diffEditor.insertedTextBackground": "#2EE59D24",
      "diffEditor.removedTextBackground": "#FF4D4D2E",
      "diffEditor.insertedLineBackground": "#2EE59D12",
      "diffEditor.removedLineBackground": "#FF4D4D16",
      "diffEditor.diagonalFill": "#FFFFFF0A",
      "diffEditorGutter.insertedLineBackground": "#2EE59D1F",
      "diffEditorGutter.removedLineBackground": "#FF4D4D24",
    },
  });
}

/** FiveM `.cfg` and `visualsettings.dat` have no Monaco grammar: small Monarch ones. */
function registerLanguages(monaco: Monaco) {
  monaco.languages.register({ id: "cfg", extensions: [".cfg"] });
  monaco.languages.setMonarchTokensProvider("cfg", {
    ignoreCase: true,
    keywords: ["set", "seta", "sets", "setr", "bind", "rbind", "unbind", "unbindall", "exec", "ensure", "start", "stop", "restart", "add_ace", "add_principal", "sv_pureLevel", "connect", "quit", "say", "toggle"],
    tokenizer: {
      root: [
        [/\/\/.*$/, "comment"],
        [/#.*$/, "comment"],
        [/^\s*[a-z_+\-][\w+\-.]*/, { cases: { "@keywords": "keyword", "@default": "type" } }],
        [/"[^"]*"/, "string"],
        [/-?\d+(\.\d+)?\b/, "number"],
        [/[+\-]?[A-Za-z_][\w.\-]*/, "identifier"],
      ],
    },
  });
  monaco.languages.setLanguageConfiguration("cfg", { comments: { lineComment: "//" }, autoClosingPairs: [{ open: '"', close: '"' }] });

  monaco.languages.register({ id: "visualsettings" });
  monaco.languages.setMonarchTokensProvider("visualsettings", {
    tokenizer: {
      root: [
        [/#.*$/, "comment"],
        [/\/\/.*$/, "comment"],
        [/^\s*[A-Za-z_.][\w.]*/, "key"],
        [/-?\d*\.?\d+(e[+-]?\d+)?f?/i, "number"],
      ],
    },
  });
  monaco.languages.setLanguageConfiguration("visualsettings", { comments: { lineComment: "#" } });
}

/** Shared editor options: the app's fonts, no Windows chrome. */
export const EDITOR_OPTIONS: M.editor.IStandaloneEditorConstructionOptions = {
  theme: THEME,
  fontFamily: '"JetBrains Mono", ui-monospace, monospace',
  fontSize: 13,
  lineHeight: 20,
  fontLigatures: false,
  minimap: { enabled: true, renderCharacters: false, scale: 1, maxColumn: 80 },
  scrollBeyondLastLine: false,
  smoothScrolling: true,
  cursorBlinking: "smooth",
  cursorSmoothCaretAnimation: "on",
  renderLineHighlight: "all",
  padding: { top: 12, bottom: 12 },
  scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10, useShadows: false },
  overviewRulerBorder: false,
  hideCursorInOverviewRuler: true,
  guides: { indentation: true, bracketPairs: false },
  automaticLayout: true,
  fixedOverflowWidgets: true,
  unicodeHighlight: { ambiguousCharacters: false },
  stickyScroll: { enabled: false },
};
