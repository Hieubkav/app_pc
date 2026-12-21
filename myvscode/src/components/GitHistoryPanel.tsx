import { useState } from "react";
import { CloudDownload, RefreshCw, GitCommitHorizontal, ChevronDown, ChevronRight, FileDiff } from "lucide-react";
import { api, GitCommitFile } from "../lib/api";
import { useAppStore } from "../store/useAppStore";
import { FileIcon } from "./FileIcon";
import { GitFileTree } from "./GitFileTree";

export function GitHistoryPanel() {
  const {
    workspaceFolders,
    workspaceRoot,
    setActiveFolder,
    gitInfo,
    gitCommits,
    gitLoading,
    allBranchesCommits,
    loadCommits,
    refreshGit,
    openDiff,
    pushToast,
  } = useAppStore();

  const [expandedHash, setExpandedHash] = useState<string | null>(null);
  const [commitFilesMap, setCommitFilesMap] = useState<Record<string, GitCommitFile[]>>({});
  const [fetching, setFetching] = useState(false);

  const toggleCommit = async (hash: string) => {
    if (expandedHash === hash) {
      setExpandedHash(null);
      return;
    }
    setExpandedHash(hash);
    if (!commitFilesMap[hash] && workspaceRoot) {
      try {
        const files = await api.gitCommitFiles(workspaceRoot, hash);
        setCommitFilesMap((prev) => ({ ...prev, [hash]: files }));
      } catch (e) {
        pushToast(String(e), "error");
      }
    }
  };

  const handleFetchGitHub = async () => {
    if (!workspaceRoot) return;
    setFetching(true);
    try {
      const out = await api.gitFetch(workspaceRoot);
      await refreshGit();
      await loadCommits(allBranchesCommits);
      pushToast(out, "success");
    } catch (e) {
      pushToast(String(e), "error");
    } finally {
      setFetching(false);
    }
  };

  return (
    <>
      <div className="sidebar-header">
        <span>GitHub / Commits</span>
        {workspaceRoot && gitInfo?.is_repo && (
          <div className="sidebar-actions">
            <button
              className="icon-btn"
              title="Fetch commits mới nhất từ GitHub"
              disabled={fetching}
              onClick={handleFetchGitHub}
            >
              <CloudDownload size={14} />
            </button>
            <button
              className="icon-btn"
              title="Tải lại commits"
              disabled={gitLoading}
              onClick={() => loadCommits(allBranchesCommits)}
            >
              <RefreshCw size={13} />
            </button>
          </div>
        )}
      </div>

      <div className="sidebar-body">
        {workspaceFolders.length > 1 && (
          <div style={{ padding: "8px 10px 2px" }}>
            <select
              className="vs-input"
              value={workspaceRoot ?? ""}
              onChange={(e) => setActiveFolder(e.target.value)}
            >
              {workspaceFolders.map((f) => (
                <option key={f} value={f} style={{ background: "#15232d", color: "#fff" }}>
                  Repo: {f.replace(/[\\/]+$/, "").split(/[\\/]/).pop()}
                </option>
              ))}
            </select>
          </div>
        )}
        {!workspaceRoot ? (
          <div style={{ padding: 12, color: "var(--fg-muted)" }}>Mở dự án để xem lịch sử commit.</div>
        ) : !gitInfo?.is_repo ? (
          <div style={{ padding: 12, color: "var(--fg-muted)" }}>Không có Git repository.</div>
        ) : (
          <>
            <div
              style={{
                padding: "8px 10px",
                borderBottom: "1px solid var(--border-subtle)",
                display: "flex",
                flexDirection: "column",
                gap: 6,
              }}
            >
              {gitInfo.github_slug && (
                <div style={{ fontSize: 11.5, color: "var(--fg-bright)", fontWeight: 600 }}>
                  GitHub: {gitInfo.github_slug}
                </div>
              )}
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  className={allBranchesCommits ? "vs-btn" : "vs-btn-secondary"}
                  style={{ flex: 1, fontSize: 11, padding: "4px 6px" }}
                  onClick={() => loadCommits(true)}
                >
                  Tất cả + origin
                </button>
                <button
                  className={!allBranchesCommits ? "vs-btn" : "vs-btn-secondary"}
                  style={{ flex: 1, fontSize: 11, padding: "4px 6px" }}
                  onClick={() => loadCommits(false)}
                >
                  Nhánh hiện tại
                </button>
              </div>
              <button
                className="vs-btn-secondary"
                style={{ justifyContent: "center", fontSize: 11.5 }}
                disabled={fetching}
                onClick={handleFetchGitHub}
              >
                <CloudDownload size={13} />
                {fetching ? "Đang tải từ GitHub..." : "Load Commits mới từ GitHub (Fetch)"}
              </button>
            </div>

            {gitLoading && (
              <div style={{ padding: 12, color: "var(--fg-muted)" }}>Đang tải commits...</div>
            )}

            {gitCommits.map((c) => {
              const isOpen = expandedHash === c.hash;
              const files = commitFilesMap[c.hash];
              return (
                <div key={c.hash}>
                  <div
                    className={`commit-row ${isOpen ? "expanded" : ""}`}
                    onClick={() => toggleCommit(c.hash)}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 5 }}>
                      {isOpen ? (
                        <ChevronDown size={13} style={{ flexShrink: 0 }} />
                      ) : (
                        <ChevronRight size={13} style={{ flexShrink: 0 }} />
                      )}
                      <GitCommitHorizontal size={13} color="var(--accent)" style={{ flexShrink: 0 }} />
                      <span
                        style={{
                          color: "var(--fg-bright)",
                          fontWeight: 500,
                          fontSize: 12.5,
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                        }}
                        title={c.subject}
                      >
                        {c.subject}
                      </span>
                    </div>

                    {c.refs.length > 0 && (
                      <div style={{ marginTop: 4, paddingLeft: 18 }}>
                        {c.refs.map((r) => (
                          <span
                            key={r}
                            className={`commit-ref ${r.includes("origin/") ? "remote" : ""}`}
                          >
                            {r}
                          </span>
                        ))}
                      </div>
                    )}

                    <div
                      style={{
                        display: "flex",
                        justifyContent: "space-between",
                        fontSize: 11,
                        color: "var(--fg-muted)",
                        marginTop: 3,
                        paddingLeft: 18,
                      }}
                    >
                      <span>{c.author}</span>
                      <span>
                        <code style={{ marginRight: 6 }}>{c.short_hash}</code>
                        {c.relative_date}
                      </span>
                    </div>
                  </div>

                  {isOpen && (
                    <div className="commit-files-box">
                      {!files ? (
                        <div style={{ padding: "4px 10px", fontSize: 11.5, color: "var(--fg-muted)" }}>
                          Đang tải danh sách file...
                        </div>
                      ) : files.length === 0 ? (
                        <div style={{ padding: "4px 10px", fontSize: 11.5, color: "var(--fg-muted)" }}>
                          Không có file thay đổi (merge commit).
                        </div>
                      ) : (
                        <GitFileTree
                          items={files}
                          baseIndent={6}
                          renderFileRow={(f, name, depth) => (
                            <div
                              key={`${c.hash}:${f.path}`}
                              className="tree-row"
                              style={{ paddingLeft: 18 + depth * 12 }}
                              onClick={() => openDiff(f.path, "commit", c.hash, f.old_path)}
                              title={`Xem Diff ${f.path} tại commit ${c.short_hash}`}
                            >
                              <FileIcon name={name} size={13} />
                              <span className="tree-name" style={{ fontSize: 12 }}>
                                {name}
                              </span>
                              <FileDiff size={12} style={{ opacity: 0.65, flexShrink: 0 }} />
                              <span className={`git-badge git-${f.status}`}>{f.status}</span>
                            </div>
                          )}
                        />
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </>
        )}
      </div>
    </>
  );
}
