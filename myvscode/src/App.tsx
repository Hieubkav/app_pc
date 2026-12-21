import { useEffect, useState } from "react";
import { X } from "lucide-react";
import { api } from "./lib/api";
import { useAppStore } from "./store/useAppStore";
import { TitleBar } from "./components/TitleBar";
import { ActivityBar } from "./components/ActivityBar";
import { ExplorerPanel } from "./components/ExplorerPanel";
import { SearchPanel } from "./components/SearchPanel";
import { SourceControlPanel } from "./components/SourceControlPanel";
import { GitHistoryPanel } from "./components/GitHistoryPanel";
import { EditorArea } from "./components/EditorArea";
import { TerminalPanel } from "./components/TerminalPanel";
import { StatusBar } from "./components/StatusBar";
import { QuickOpenModal } from "./components/QuickOpenModal";

export function App() {
  const {
    sidebarOpen,
    sidebarTab,
    terminalOpen,
    terminalDock,
    toasts,
    dismissToast,
    openWorkspace,
    restoreWorkspaceFolders,
    workspaceFolders,
    recentWorkspaces,
    saveTab,
    toggleSidebar,
    toggleTerminal,
    setQuickOpenVisible,
    setSidebarTab,
    closeTab,
    activeTabId,
    pickAndOpenFolder,
  } = useAppStore();

  const [sidebarWidth, setSidebarWidth] = useState(270);
  const [terminalHeight, setTerminalHeight] = useState(240);
  const [terminalWidth, setTerminalWidth] = useState(440);

  // Startup: open CLI path arg or last recent project
  useEffect(() => {
    (async () => {
      try {
        const argPath = await api.getStartupPath();
        if (argPath) {
          await openWorkspace(argPath);
          return;
        }
      } catch {}
      if (workspaceFolders.length > 0) {
        restoreWorkspaceFolders(workspaceFolders).catch(() => {});
      } else if (recentWorkspaces.length > 0) {
        openWorkspace(recentWorkspaces[0]).catch(() => {});
      }
    })();
  }, []);

  // Global VS Code keyboard shortcuts
  useEffect(() => {
    let chordK = false;
    let chordTimer: number | null = null;

    const onKeyDown = (e: KeyboardEvent) => {
      const ctrl = e.ctrlKey || e.metaKey;

      if (chordK && ctrl && e.key.toLowerCase() === "o") {
        e.preventDefault();
        chordK = false;
        pickAndOpenFolder();
        return;
      }

      if (ctrl && !e.shiftKey && e.key.toLowerCase() === "k") {
        chordK = true;
        if (chordTimer) window.clearTimeout(chordTimer);
        chordTimer = window.setTimeout(() => (chordK = false), 1200);
        return;
      }

      if (ctrl && !e.shiftKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        saveTab();
      } else if (ctrl && !e.shiftKey && e.key.toLowerCase() === "p") {
        e.preventDefault();
        setQuickOpenVisible(true);
      } else if (ctrl && !e.shiftKey && e.key.toLowerCase() === "b") {
        e.preventDefault();
        toggleSidebar();
      } else if (ctrl && (e.key === "`" || e.code === "Backquote")) {
        e.preventDefault();
        toggleTerminal();
      } else if (ctrl && !e.shiftKey && e.key.toLowerCase() === "w") {
        if (activeTabId) {
          e.preventDefault();
          closeTab(activeTabId);
        }
      } else if (ctrl && e.shiftKey && e.key.toLowerCase() === "e") {
        e.preventDefault();
        setSidebarTab("explorer");
      } else if (ctrl && e.shiftKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        setSidebarTab("search");
      } else if (ctrl && e.shiftKey && e.key.toLowerCase() === "g") {
        e.preventDefault();
        setSidebarTab("git");
      } else if (ctrl && e.shiftKey && e.key.toLowerCase() === "h") {
        e.preventDefault();
        setSidebarTab("commits");
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeTabId, closeTab, pickAndOpenFolder, saveTab, setQuickOpenVisible, setSidebarTab, toggleSidebar, toggleTerminal]);

  const startResizeSidebar = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = sidebarWidth;
    const onMove = (ev: MouseEvent) => {
      setSidebarWidth(Math.max(180, Math.min(540, startW + (ev.clientX - startX))));
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const startResizeTerminal = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = terminalHeight;
    const onMove = (ev: MouseEvent) => {
      setTerminalHeight(Math.max(130, Math.min(540, startH - (ev.clientY - startY))));
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const startResizeTerminalRight = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = terminalWidth;
    const onMove = (ev: MouseEvent) => {
      setTerminalWidth(Math.max(260, Math.min(820, startW - (ev.clientX - startX))));
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  return (
    <div
      className="workbench"
      onContextMenu={(e) => {
        const target = e.target as HTMLElement | null;
        if (
          target &&
          (target.closest(".monaco-editor") ||
            target.closest(".xterm") ||
            target.tagName === "INPUT" ||
            target.tagName === "TEXTAREA")
        ) {
          return;
        }
        e.preventDefault();
      }}
    >
      <TitleBar />

      <div className="main-area">
        <ActivityBar />

        {sidebarOpen && (
          <>
            <aside className="sidebar" style={{ width: sidebarWidth }}>
              {sidebarTab === "explorer" && <ExplorerPanel />}
              {sidebarTab === "search" && <SearchPanel />}
              {sidebarTab === "git" && <SourceControlPanel />}
              {sidebarTab === "commits" && <GitHistoryPanel />}
            </aside>
            <div className="resize-handle-v" onMouseDown={startResizeSidebar} />
          </>
        )}

        <main
          className="center-column"
          style={{ flexDirection: terminalDock === "right" ? "row" : "column" }}
        >
          <EditorArea />
          {terminalOpen && terminalDock === "bottom" && (
            <div className="resize-handle-h" onMouseDown={startResizeTerminal} />
          )}
          {terminalOpen && terminalDock === "right" && (
            <div className="resize-handle-v" onMouseDown={startResizeTerminalRight} />
          )}
          <TerminalPanel size={terminalDock === "right" ? terminalWidth : terminalHeight} />
        </main>
      </div>

      <StatusBar />
      <QuickOpenModal />

      {toasts.length > 0 && (
        <div className="toast-stack">
          {toasts.map((t) => (
            <div key={t.id} className={`toast-item ${t.kind}`}>
              <span style={{ wordBreak: "break-word" }}>{t.message}</span>
              <button className="icon-btn" style={{ width: 20, height: 20 }} onClick={() => dismissToast(t.id)}>
                <X size={12} />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

export default App;
