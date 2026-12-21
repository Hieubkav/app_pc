import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, X, Search } from "lucide-react";
import { useAppStore } from "../store/useAppStore";

export function TitleBar() {
  const {
    workspaceRoot,
    workspaceFolders,
    pickAndOpenFolder,
    pickAndAddFolder,
    closeWorkspace,
    saveTab,
    toggleSidebar,
    toggleTerminal,
    setQuickOpenVisible,
    refreshGit,
    loadCommits,
    setSidebarTab,
  } = useAppStore();

  const [openMenu, setOpenMenu] = useState<string | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const close = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setOpenMenu(null);
      }
    };
    window.addEventListener("mousedown", close);
    return () => window.removeEventListener("mousedown", close);
  }, []);

  const appWindow = getCurrentWindow();
  const baseName = workspaceRoot
    ? workspaceRoot.replace(/[\\/]+$/, "").split(/[\\/]/).pop()
    : "my-vscode";
  const projectName =
    workspaceFolders.length > 1
      ? `${baseName} (+${workspaceFolders.length - 1} folders)`
      : baseName;

  const runAction = (fn: () => void) => {
    setOpenMenu(null);
    fn();
  };

  return (
    <div className="titlebar" data-tauri-drag-region>
      <div className="titlebar-left" ref={menuRef}>
        <div className="titlebar-brand" data-tauri-drag-region>
          <svg width="16" height="16" viewBox="0 0 512 512" fill="none" style={{ flexShrink: 0 }}>
            <line x1="82" y1="168" x2="392" y2="412" stroke="#006CC4" strokeWidth="74" strokeLinecap="round" />
            <line x1="82" y1="344" x2="392" y2="100" stroke="#22B2FF" strokeWidth="74" strokeLinecap="round" />
            <line x1="400" y1="104" x2="400" y2="408" stroke="#FFC600" strokeWidth="86" strokeLinecap="round" />
          </svg>
          <span>my-vscode</span>
        </div>

        <div style={{ position: "relative" }}>
          <button
            className={`menu-btn ${openMenu === "file" ? "active" : ""}`}
            onClick={() => setOpenMenu(openMenu === "file" ? null : "file")}
          >
            File
          </button>
          {openMenu === "file" && (
            <div className="menu-dropdown">
              <button className="menu-item" onClick={() => runAction(pickAndOpenFolder)}>
                <span>Open Folder...</span>
                <span className="menu-shortcut">Ctrl+K Ctrl+O</span>
              </button>
              <button className="menu-item" onClick={() => runAction(pickAndAddFolder)}>
                <span>Add Folder to Workspace...</span>
              </button>
              {workspaceFolders.length > 0 && (
                <button className="menu-item" onClick={() => runAction(closeWorkspace)}>
                  <span>Close Workspace</span>
                </button>
              )}
              <div className="menu-sep" />
              <button className="menu-item" onClick={() => runAction(() => saveTab())}>
                <span>Save</span>
                <span className="menu-shortcut">Ctrl+S</span>
              </button>
              <div className="menu-sep" />
              <button className="menu-item" onClick={() => appWindow.close()}>
                <span>Exit</span>
              </button>
            </div>
          )}
        </div>

        <div style={{ position: "relative" }}>
          <button
            className={`menu-btn ${openMenu === "view" ? "active" : ""}`}
            onClick={() => setOpenMenu(openMenu === "view" ? null : "view")}
          >
            View
          </button>
          {openMenu === "view" && (
            <div className="menu-dropdown">
              <button className="menu-item" onClick={() => runAction(() => setQuickOpenVisible(true))}>
                <span>Quick Open File...</span>
                <span className="menu-shortcut">Ctrl+P</span>
              </button>
              <button className="menu-item" onClick={() => runAction(toggleSidebar)}>
                <span>Toggle Sidebar</span>
                <span className="menu-shortcut">Ctrl+B</span>
              </button>
              <button className="menu-item" onClick={() => runAction(toggleTerminal)}>
                <span>Toggle Terminal</span>
                <span className="menu-shortcut">Ctrl+`</span>
              </button>
              <div className="menu-sep" />
              <button className="menu-item" onClick={() => runAction(() => setSidebarTab("git"))}>
                <span>Source Control (Diff)</span>
                <span className="menu-shortcut">Ctrl+Shift+G</span>
              </button>
              <button className="menu-item" onClick={() => runAction(() => setSidebarTab("commits"))}>
                <span>GitHub / Commit History</span>
                <span className="menu-shortcut">Ctrl+Shift+H</span>
              </button>
            </div>
          )}
        </div>

        <div style={{ position: "relative" }}>
          <button
            className={`menu-btn ${openMenu === "terminal" ? "active" : ""}`}
            onClick={() => setOpenMenu(openMenu === "terminal" ? null : "terminal")}
          >
            Terminal
          </button>
          {openMenu === "terminal" && (
            <div className="menu-dropdown">
              <button className="menu-item" onClick={() => runAction(toggleTerminal)}>
                <span>Toggle PowerShell Terminal</span>
                <span className="menu-shortcut">Ctrl+`</span>
              </button>
              <button
                className="menu-item"
                onClick={() =>
                  runAction(() => {
                    refreshGit();
                    loadCommits();
                  })
                }
              >
                <span>Refresh Git & Commits</span>
              </button>
            </div>
          )}
        </div>
      </div>

      <div className="titlebar-center" data-tauri-drag-region>
        <button
          className="quick-search-pill"
          onClick={() => setQuickOpenVisible(true)}
          title="Tìm file nhanh (Ctrl+P)"
        >
          <Search size={13} />
          <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
            {projectName}
          </span>
          <span style={{ marginLeft: "auto", color: "var(--fg-muted)", fontSize: 11 }}>Ctrl+P</span>
        </button>
      </div>

      <div className="window-controls">
        <button className="win-btn" onClick={() => appWindow.minimize()} title="Minimize">
          <Minus size={14} />
        </button>
        <button className="win-btn" onClick={() => appWindow.toggleMaximize()} title="Maximize / Restore">
          <Square size={12} />
        </button>
        <button className="win-btn close" onClick={() => appWindow.close()} title="Close">
          <X size={14} />
        </button>
      </div>
    </div>
  );
}
