import { useState } from "react";
import { GitBranch, RefreshCw, TerminalSquare, ArrowDown, ArrowUp, Check } from "lucide-react";
import { api, GitBranchItem } from "../lib/api";
import { useAppStore } from "../store/useAppStore";

export function StatusBar() {
  const {
    workspaceRoot,
    gitInfo,
    tabs,
    activeTabId,
    cursor,
    toggleTerminal,
    refreshGit,
    loadCommits,
    pushToast,
  } = useAppStore();

  const [branchMenuOpen, setBranchMenuOpen] = useState(false);
  const [branches, setBranches] = useState<GitBranchItem[]>([]);

  const activeTab = tabs.find((t) => t.id === activeTabId);

  const openBranchPicker = async () => {
    if (!workspaceRoot || !gitInfo?.is_repo) return;
    if (branchMenuOpen) {
      setBranchMenuOpen(false);
      return;
    }
    try {
      const list = await api.gitBranches(workspaceRoot);
      setBranches(list);
      setBranchMenuOpen(true);
    } catch (e) {
      pushToast(String(e), "error");
    }
  };

  const handleCheckout = async (name: string) => {
    setBranchMenuOpen(false);
    if (!workspaceRoot) return;
    try {
      await api.gitCheckout(workspaceRoot, name);
      await refreshGit();
      await loadCommits();
      pushToast(`Đã chuyển nhánh sang ${name}`, "success");
    } catch (e) {
      pushToast(String(e), "error");
    }
  };

  const handleSync = async () => {
    if (!workspaceRoot || !gitInfo?.is_repo) return;
    try {
      const out = await api.gitFetch(workspaceRoot);
      await refreshGit();
      await loadCommits();
      pushToast(out, "success");
    } catch (e) {
      pushToast(String(e), "error");
    }
  };

  return (
    <div className="status-bar" style={{ position: "relative" }}>
      <div className="status-group">
        {gitInfo?.is_repo && (
          <>
            <button className="status-item" onClick={openBranchPicker} title="Đổi nhánh Git">
              <GitBranch size={12} />
              <span>{gitInfo.branch || "HEAD"}</span>
            </button>
            <button className="status-item" onClick={handleSync} title="Fetch từ GitHub">
              <RefreshCw size={11} />
              <ArrowDown size={11} />
              <span>{gitInfo.behind}</span>
              <ArrowUp size={11} />
              <span>{gitInfo.ahead}</span>
            </button>
            {gitInfo.github_slug && (
              <span className="status-item" style={{ cursor: "default", opacity: 0.9 }}>
                GitHub: {gitInfo.github_slug}
              </span>
            )}
          </>
        )}
      </div>

      <div className="status-group">
        {activeTab && (
          <>
            <span className="status-item" style={{ cursor: "default" }}>
              Ln {cursor.line}, Col {cursor.column}
            </span>
            <span className="status-item" style={{ cursor: "default" }}>
              UTF-8
            </span>
            <span className="status-item" style={{ cursor: "default", textTransform: "uppercase" }}>
              {activeTab.language}
            </span>
          </>
        )}
        <button className="status-item" onClick={toggleTerminal} title="Mở/ẩn Terminal (Ctrl+`)">
          <TerminalSquare size={12} />
          <span>Terminal</span>
        </button>
      </div>

      {branchMenuOpen && (
        <div
          className="menu-dropdown"
          style={{
            top: "auto",
            bottom: 24,
            left: 6,
            maxHeight: 280,
            overflowY: "auto",
            minWidth: 240,
          }}
        >
          <div style={{ padding: "4px 12px", fontSize: 11, color: "var(--fg-muted)" }}>
            Chọn nhánh để checkout
          </div>
          {branches.map((b) => (
            <button key={b.name} className="menu-item" onClick={() => handleCheckout(b.name)}>
              <span>{b.name}</span>
              {b.is_current && <Check size={13} color="var(--git-added)" />}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
