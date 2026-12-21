import {
  Files,
  Search,
  GitBranch,
  History,
  FolderOpen,
  TerminalSquare,
} from "lucide-react";
import { useAppStore } from "../store/useAppStore";

export function ActivityBar() {
  const {
    sidebarTab,
    sidebarOpen,
    setSidebarTab,
    gitStatus,
    pickAndOpenFolder,
    terminalOpen,
    toggleTerminal,
  } = useAppStore();

  const changeCount = gitStatus.staged.length + gitStatus.unstaged.length;

  return (
    <div className="activity-bar">
      <div className="activity-group">
        <button
          className={`activity-btn ${sidebarOpen && sidebarTab === "explorer" ? "active" : ""}`}
          onClick={() => setSidebarTab("explorer")}
          title="Explorer (Ctrl+Shift+E)"
        >
          <Files size={22} strokeWidth={1.6} />
        </button>

        <button
          className={`activity-btn ${sidebarOpen && sidebarTab === "search" ? "active" : ""}`}
          onClick={() => setSidebarTab("search")}
          title="Search (Ctrl+Shift+F)"
        >
          <Search size={22} strokeWidth={1.6} />
        </button>

        <button
          className={`activity-btn ${sidebarOpen && sidebarTab === "git" ? "active" : ""}`}
          onClick={() => setSidebarTab("git")}
          title="Source Control & Diff (Ctrl+Shift+G)"
        >
          <GitBranch size={22} strokeWidth={1.6} />
          {changeCount > 0 && <span className="activity-badge">{changeCount}</span>}
        </button>

        <button
          className={`activity-btn ${sidebarOpen && sidebarTab === "commits" ? "active" : ""}`}
          onClick={() => setSidebarTab("commits")}
          title="GitHub / Git Commits History (Ctrl+Shift+H)"
        >
          <History size={22} strokeWidth={1.6} />
        </button>
      </div>

      <div className="activity-group">
        <button
          className={`activity-btn ${terminalOpen ? "active" : ""}`}
          onClick={toggleTerminal}
          title="Toggle Terminal (Ctrl+`)"
        >
          <TerminalSquare size={20} strokeWidth={1.6} />
        </button>
        <button className="activity-btn" onClick={pickAndOpenFolder} title="Mở thư mục dự án">
          <FolderOpen size={20} strokeWidth={1.6} />
        </button>
      </div>
    </div>
  );
}
