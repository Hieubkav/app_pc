import * as monaco from "monaco-editor";
import { loader } from "@monaco-editor/react";
import editorWorker from "monaco-editor/esm/vs/editor/editor.worker?worker";

// Use only the lightweight core editor worker (for diffing & fast text ops).
// Skipping the 6MB ts/css/html/json language-service workers cuts ~100MB+ V8 RAM
// while preserving 100% Monarch syntax highlighting, Diff, multi-cursor & word suggestions.
self.MonacoEnvironment = {
  getWorker() {
    return new editorWorker();
  },
};

loader.config({ monaco });

// Disable heavy built-in TS/JS semantic/syntax background diagnostics
monaco.languages.typescript.typescriptDefaults.setDiagnosticsOptions({
  noSemanticValidation: true,
  noSyntaxValidation: true,
  noSuggestionDiagnostics: true,
});
monaco.languages.typescript.javascriptDefaults.setDiagnosticsOptions({
  noSemanticValidation: true,
  noSyntaxValidation: true,
  noSuggestionDiagnostics: true,
});
monaco.languages.typescript.typescriptDefaults.setEagerModelSync(false);
monaco.languages.typescript.javascriptDefaults.setEagerModelSync(false);

monaco.editor.defineTheme("cobalt2", {
  base: "vs-dark",
  inherit: true,
  rules: [
    { token: "", foreground: "ffffff", background: "193549" },
    { token: "comment", foreground: "0088ff", fontStyle: "italic" },
    { token: "keyword", foreground: "ff9d00" },
    { token: "string", foreground: "a5ff90" },
    { token: "number", foreground: "ff628c" },
    { token: "type", foreground: "80ffbb" },
    { token: "identifier", foreground: "e1efff" },
    { token: "delimiter", foreground: "ffc600" },
    { token: "tag", foreground: "9effff" },
    { token: "attribute.name", foreground: "ffc600" },
    { token: "attribute.value", foreground: "a5ff90" },
  ],
  colors: {
    "editor.background": "#193549",
    "editor.foreground": "#ffffff",
    "editorCursor.foreground": "#ffc600",
    "editor.lineHighlightBackground": "#1f4662",
    "editorLineNumber.foreground": "#5d7f99",
    "editorLineNumber.activeForeground": "#ffc600",
    "editor.selectionBackground": "#0050a4",
    "diffEditor.insertedTextBackground": "#3ad90033",
    "diffEditor.removedTextBackground": "#ff008833",
  },
});

export function disposeFileModel(filePath: string) {
  const norm = filePath.replace(/\\/g, "/");
  for (const model of monaco.editor.getModels()) {
    const uriStr = model.uri.toString();
    if (uriStr.endsWith(encodeURI(norm)) || model.uri.path.toLowerCase().endsWith(norm.toLowerCase())) {
      model.dispose();
    }
  }
}

export function disposeAllModels() {
  for (const model of monaco.editor.getModels()) {
    model.dispose();
  }
}

export function detectLanguage(filename: string): string {
  const lower = filename.toLowerCase();
  if (lower.endsWith(".blade.php")) return "html";
  if (lower === "dockerfile" || lower.startsWith("dockerfile.")) return "dockerfile";
  const ext = lower.split(".").pop() ?? "";
  const map: Record<string, string> = {
    ts: "typescript",
    tsx: "typescript",
    mts: "typescript",
    cts: "typescript",
    js: "javascript",
    jsx: "javascript",
    mjs: "javascript",
    cjs: "javascript",
    json: "json",
    jsonc: "json",
    html: "html",
    htm: "html",
    css: "css",
    scss: "scss",
    less: "less",
    php: "php",
    rs: "rust",
    py: "python",
    go: "go",
    sql: "sql",
    md: "markdown",
    mdx: "markdown",
    yml: "yaml",
    yaml: "yaml",
    toml: "ini",
    ini: "ini",
    env: "ini",
    sh: "shell",
    bash: "shell",
    ps1: "powershell",
    xml: "xml",
    svg: "xml",
    prisma: "graphql",
    graphql: "graphql",
    c: "c",
    cpp: "cpp",
    h: "cpp",
    java: "java",
    cs: "csharp",
    vue: "html",
  };
  return map[ext] ?? "plaintext";
}

export { monaco };
