import { useEffect, useRef } from "react";
import Editor, { DiffEditor } from "@monaco-editor/react";
import type * as Monaco from "monaco-editor";
import { FolderOpen, FolderPlus, GitBranch, TerminalSquare, Search, FileCode2 } from "lucide-react";
import { useAppStore } from "../store/useAppStore";
import { EditorTabs } from "./EditorTabs";

export function EditorArea() {
  const {
    tabs,
    activeTabId,
    diffSideBySide,
    toggleDiffSideBySide,
    updateFileContent,
    saveTab,
    setCursor,
    workspaceRoot,
    recentWorkspaces,
    pickAndOpenFolder,
    pickAndAddFolder,
    openWorkspace,
    openFile,
    toggleTerminal,
    setSidebarTab,
    setQuickOpenVisible,
  } = useAppStore();

  const activeTab = tabs.find((t) => t.id === activeTabId) ?? null;
  const editorRef = useRef<Monaco.editor.IStandaloneCodeEditor | null>(null);
  const diffEditorRef = useRef<Monaco.editor.IStandaloneDiffEditor | null>(null);
  const autoSaveTimer = useRef<number | null>(null);

  // Dispose diff models cleanly when switching away from a diff tab
  useEffect(() => {
    return () => {
      const de = diffEditorRef.current;
      if (de) {
        const model = de.getModel();
        try {
          de.setModel(null);
          model?.original?.dispose();
          model?.modified?.dispose();
        } catch {}
        diffEditorRef.current = null;
      }
    };
  }, [activeTab?.id]);

  useEffect(() => {
    if (activeTab?.kind === "file" && activeTab.revealLine && editorRef.current) {
      const ln = activeTab.revealLine;
      editorRef.current.revealLineInCenter(ln);
      editorRef.current.setPosition({ lineNumber: ln, column: 1 });
      editorRef.current.focus();
    }
  }, [activeTab?.id, activeTab?.revealLine]);

  const handleEditorChange = (val: string | undefined) => {
    if (!activeTab || activeTab.kind !== "file" || val === undefined) return;
    updateFileContent(activeTab.id, val);
    if (autoSaveTimer.current) window.clearTimeout(autoSaveTimer.current);
    const tabId = activeTab.id;
    autoSaveTimer.current = window.setTimeout(() => {
      saveTab(tabId);
    }, 900);
  };

  const monacoTheme = "cobalt2";

  return (
    <div className="editor-wrap">
      <EditorTabs />

      {!activeTab ? (
        <div className="welcome-screen">
          <div style={{ fontSize: 26, fontWeight: 700, color: "var(--fg-bright)", letterSpacing: -0.5 }}>
            my-vscode
          </div>
          <div style={{ fontSize: 13, maxWidth: 420, textAlign: "center", lineHeight: 1.55 }}>
            Siêu nhẹ · Ruột Monaco Editor &amp; Diff chuẩn VS Code · Terminal PowerShell thật · Xem &amp;
            Diff Commits GitHub
          </div>

          <div style={{ display: "flex", gap: 10, flexWrap: "wrap", justifyContent: "center" }}>
            <button className="vs-btn" onClick={pickAndOpenFolder}>
              <FolderOpen size={14} /> Mở thư mục dự án
            </button>
            <button className="vs-btn-secondary" onClick={pickAndAddFolder}>
              <FolderPlus size={14} /> Add Folder to Workspace
            </button>
            <button className="vs-btn-secondary" onClick={() => setQuickOpenVisible(true)} disabled={!workspaceRoot}>
              <Search size={14} /> Tìm file (Ctrl+P)
            </button>
            <button className="vs-btn-secondary" onClick={() => setSidebarTab("commits")} disabled={!workspaceRoot}>
              <GitBranch size={14} /> Xem GitHub Commits
            </button>
            <button className="vs-btn-secondary" onClick={toggleTerminal}>
              <TerminalSquare size={14} /> Mở Terminal (Ctrl+`)
            </button>
          </div>

          {recentWorkspaces.length > 0 && (
            <div style={{ marginTop: 10, width: "100%", maxWidth: 460 }}>
              <div
                style={{
                  fontSize: 11.5,
                  textTransform: "uppercase",
                  letterSpacing: 0.6,
                  marginBottom: 6,
                  color: "var(--fg-muted)",
                }}
              >
                Dự án gần đây
              </div>
              <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
                {recentWorkspaces.map((dir) => (
                  <button
                    key={dir}
                    className="menu-item"
                    style={{ borderRadius: 4, padding: "6px 10px" }}
                    onClick={() => openWorkspace(dir)}
                  >
                    <span style={{ color: "var(--accent)", fontWeight: 500 }}>
                      {dir.replace(/[\\/]+$/, "").split(/[\\/]/).pop()}
                    </span>
                    <span
                      style={{
                        color: "var(--fg-muted)",
                        fontSize: 11.5,
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        maxWidth: 270,
                        whiteSpace: "nowrap",
                      }}
                    >
                      {dir}
                    </span>
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
      ) : activeTab.kind === "diff" ? (
        <div style={{ flex: 1, display: "flex", flexDirection: "column", minHeight: 0 }}>
          <div className="diff-header-bar">
            <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
              <strong>{activeTab.originalLabel}</strong> ⟷ <strong>{activeTab.modifiedLabel}</strong>
            </span>
            <div style={{ display: "flex", alignItems: "center", gap: 6, flexShrink: 0 }}>
              {workspaceRoot && (
                <button
                  className="vs-btn-secondary"
                  style={{ padding: "2px 8px", fontSize: 11.5 }}
                  onClick={() =>
                    openFile(`${workspaceRoot}\\${activeTab.path.replace(/\//g, "\\")}`)
                  }
                  title="Mở file này để chỉnh sửa"
                >
                  <FileCode2 size={12} /> Mở file
                </button>
              )}
              <select
                className="vs-input"
                style={{ width: "auto", padding: "2px 6px", fontSize: 11.5 }}
                value={diffSideBySide ? "split" : "inline"}
                onChange={(e) => {
                  const wantSplit = e.target.value === "split";
                  if (wantSplit !== diffSideBySide) toggleDiffSideBySide();
                }}
              >
                <option value="split" style={{ background: "#15232d", color: "#fff" }}>
                  Side-by-Side Diff
                </option>
                <option value="inline" style={{ background: "#15232d", color: "#fff" }}>
                  Inline Diff
                </option>
              </select>
            </div>
          </div>
          <div style={{ flex: 1, minHeight: 0 }}>
            <DiffEditor
              key={activeTab.id}
              height="100%"
              language={activeTab.language}
              theme={monacoTheme}
              original={activeTab.original ?? ""}
              modified={activeTab.modified ?? ""}
              onMount={(editor) => {
                diffEditorRef.current = editor;
              }}
              keepCurrentOriginalModel={true}
              keepCurrentModifiedModel={true}
              options={{
                readOnly: true,
                renderSideBySide: diffSideBySide,
                fontSize: 13.5,
                fontFamily: "Consolas, 'Cascadia Code', monospace",
                minimap: { enabled: false },
                scrollBeyondLastLine: false,
                automaticLayout: true,
              }}
            />
          </div>
        </div>
      ) : (
        <div style={{ flex: 1, minHeight: 0 }}>
          <Editor
            height="100%"
            path={activeTab.path}
            language={activeTab.language}
            theme={monacoTheme}
            value={activeTab.content}
            onChange={handleEditorChange}
            onMount={(editor) => {
              editorRef.current = editor;
              editor.onDidChangeCursorPosition((ev) => {
                setCursor(ev.position.lineNumber, ev.position.column);
              });
              if (activeTab.revealLine) {
                editor.revealLineInCenter(activeTab.revealLine);
                editor.setPosition({ lineNumber: activeTab.revealLine, column: 1 });
              }
            }}
            options={{
              fontSize: 14,
              fontFamily: "Consolas, 'Cascadia Code', monospace",
              tabSize: 2,
              minimap: { enabled: true },
              smoothScrolling: true,
              cursorBlinking: "smooth",
              scrollBeyondLastLine: false,
              automaticLayout: true,
              wordWrap: "off",
              renderWhitespace: "selection",
              bracketPairColorization: { enabled: true },
            }}
          />
        </div>
      )}
    </div>
  );
}
