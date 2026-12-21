import { useEffect, useState } from "react";
import {
  Check,
  Plus,
  Minus,
  Undo2,
  RefreshCw,
  ArrowDownToLine,
  ArrowUpFromLine,
  CloudDownload,
  FileDiff,
  FileCode2,
  ListTree,
  List,
  ChevronDown,
  ChevronRight,
  GitBranch,
  GitCommitHorizontal,
  Globe,
} from "lucide-react";
import { api, GitCommitFile, GitStatusEntry } from "../lib/api";
import { useAppStore } from "../store/useAppStore";
import { FileIcon } from "./FileIcon";
import { GitFileTree } from "./GitFileTree";

export function SourceControlPanel() {
  const {
    workspaceFolders,
    workspaceRoot,
    setActiveFolder,
    gitInfo,
    gitStatus,
    gitBranches,
    gitCommits,
    gitLoading,
    allBranchesCommits,
    refreshGit,
    loadCommits,
    openDiff,
    openFile,
    pushToast,
  } = useAppStore();

  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [viewAsTree, setViewAsTree] = useState(true);

  // Collapsible VS Code Source Control sections (Diff/Changes open by default, others collapsed)
  const [openStaged, setOpenStaged] = useState(false);
  const [openChanges, setOpenChanges] = useState(true);
  const [openBranches, setOpenBranches] = useState(false);
  const [openGraph, setOpenGraph] = useState(false);

  // Git Diff mode dropdown: "working" or "branch:<branchName>"
  const [diffScope, setDiffScope] = useState<string>("working");
  const [branchDiffFiles, setBranchDiffFiles] = useState<GitCommitFile[]>([]);
  const [loadingBranchDiff, setLoadingBranchDiff] = useState(false);

  // Create new branch inline
  const [creatingBranch, setCreatingBranch] = useState(false);
  const [newBranchName, setNewBranchName] = useState("");

  // Expanded commit in inline Git Graph / History
  const [expandedHash, setExpandedHash] = useState<string | null>(null);
  const [commitFilesMap, setCommitFilesMap] = useState<Record<string, GitCommitFile[]>>({});

  useEffect(() => {
    setDiffScope("working");
    setBranchDiffFiles([]);
    setExpandedHash(null);
    setCommitFilesMap({});
  }, [workspaceRoot]);

  useEffect(() => {
    if (!workspaceRoot || diffScope === "working") {
      setBranchDiffFiles([]);
      return;
    }
    const baseBranch = diffScope.replace(/^branch:/, "");
    setLoadingBranchDiff(true);
    api
      .gitCompareBranch(workspaceRoot, baseBranch)
      .then(setBranchDiffFiles)
      .catch((e) => {
        pushToast(String(e), "error");
        setBranchDiffFiles([]);
      })
      .finally(() => setLoadingBranchDiff(false));
  }, [diffScope, workspaceRoot, pushToast]);

  const runGitAction = async (fn: () => Promise<string | void>, successMsg?: string) => {
    if (!workspaceRoot) return;
    setBusy(true);
    try {
      const res = await fn();
      await refreshGit();
      await loadCommits();
      if (successMsg) pushToast(successMsg, "success");
      else if (typeof res === "string" && res.trim()) pushToast(res.trim(), "success");
    } catch (e) {
      pushToast(String(e), "error");
    } finally {
      setBusy(false);
    }
  };

  const handleCommit = async () => {
    if (!workspaceRoot || !message.trim()) return;
    await runGitAction(async () => {
      if (gitStatus.staged.length === 0 && gitStatus.unstaged.length > 0) {
        await api.gitStage(workspaceRoot, []);
      }
      await api.gitCommit(workspaceRoot, message.trim());
      setMessage("");
      return "Commit thành công!";
    });
  };

  const handleCreateBranch = async () => {
    const trimmed = newBranchName.trim();
    setCreatingBranch(false);
    setNewBranchName("");
    if (!trimmed || !workspaceRoot) return;
    await runGitAction(
      () => api.gitCreateBranch(workspaceRoot, trimmed),
      `Đã tạo và chuyển sang nhánh "${trimmed}"`
    );
  };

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

  const renderEntry = (item: GitStatusEntry, overrideName?: string, depth?: number) => {
    const fileName = overrideName ?? (item.path.split(/[\\/]/).pop() || item.path);
    const dirPart =
      depth === undefined && item.path.includes("/")
        ? item.path.slice(0, item.path.lastIndexOf("/"))
        : "";
    const fullPath = workspaceRoot ? `${workspaceRoot}\\${item.path.replace(/\//g, "\\")}` : item.path;
    const padLeft = depth !== undefined ? 22 + depth * 12 : 12;

    return (
      <div
        key={`${item.staged ? "s" : "u"}:${item.path}`}
        className="tree-row"
        style={{ paddingLeft: padLeft }}
        onClick={() => openDiff(item.path, item.staged ? "staged" : "working")}
        title={`Click để xem Diff: ${item.path}`}
      >
        <FileIcon name={fileName} size={14} />
        <span className="tree-name">
          <span>{fileName}</span>
          {dirPart && (
            <span style={{ color: "var(--fg-muted)", fontSize: 11, marginLeft: 5 }}>{dirPart}</span>
          )}
        </span>

        <div className="tree-row-actions">
          <button
            className="icon-btn"
            style={{ width: 20, height: 20 }}
            title="Mở file để sửa"
            onClick={(e) => {
              e.stopPropagation();
              openFile(fullPath);
            }}
          >
            <FileCode2 size={12} />
          </button>
          <button
            className="icon-btn"
            style={{ width: 20, height: 20 }}
            title="Xem Diff"
            onClick={(e) => {
              e.stopPropagation();
              openDiff(item.path, item.staged ? "staged" : "working");
            }}
          >
            <FileDiff size={12} />
          </button>
          {item.staged ? (
            <button
              className="icon-btn"
              style={{ width: 20, height: 20 }}
              title="Unstage"
              onClick={(e) => {
                e.stopPropagation();
                runGitAction(() => api.gitUnstage(workspaceRoot!, [item.path]));
              }}
            >
              <Minus size={12} />
            </button>
          ) : (
            <>
              <button
                className="icon-btn"
                style={{ width: 20, height: 20 }}
                title="Discard changes"
                onClick={(e) => {
                  e.stopPropagation();
                  runGitAction(
                    () => api.gitDiscard(workspaceRoot!, item.path, item.status === "U"),
                    `Đã hoàn tác ${fileName}`
                  );
                }}
              >
                <Undo2 size={12} />
              </button>
              <button
                className="icon-btn"
                style={{ width: 20, height: 20 }}
                title="Stage"
                onClick={(e) => {
                  e.stopPropagation();
                  runGitAction(() => api.gitStage(workspaceRoot!, [item.path]));
                }}
              >
                <Plus size={12} />
              </button>
            </>
          )}
        </div>

        <span className={`git-badge git-${item.status}`}>{item.status}</span>
      </div>
    );
  };

  const localBranches = gitBranches.filter((b) => !b.is_remote);
  const remoteBranches = gitBranches.filter((b) => b.is_remote);
  const activeBaseBranch = diffScope.startsWith("branch:") ? diffScope.slice(7) : null;

  return (
    <>
      <div className="sidebar-header">
        <span>Source Control</span>
        {workspaceRoot && gitInfo?.is_repo && (
          <div className="sidebar-actions">
            <button
              className="icon-btn"
              title="Fetch từ GitHub"
              disabled={busy}
              onClick={() => runGitAction(() => api.gitFetch(workspaceRoot))}
            >
              <CloudDownload size={14} />
            </button>
            <button
              className="icon-btn"
              title="Pull từ GitHub"
              disabled={busy}
              onClick={() => runGitAction(() => api.gitPull(workspaceRoot))}
            >
              <ArrowDownToLine size={14} />
            </button>
            <button
              className="icon-btn"
              title="Push lên GitHub"
              disabled={busy}
              onClick={() => runGitAction(() => api.gitPush(workspaceRoot))}
            >
              <ArrowUpFromLine size={14} />
            </button>
            <button
              className="icon-btn"
              title={viewAsTree ? "Chuyển sang View as List" : "Chuyển sang View as Tree"}
              onClick={() => setViewAsTree((v) => !v)}
            >
              {viewAsTree ? <List size={14} /> : <ListTree size={14} />}
            </button>
            <button
              className="icon-btn"
              title="Refresh"
              disabled={busy}
              onClick={() => {
                refreshGit();
                loadCommits();
              }}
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
          <div style={{ padding: 12, color: "var(--fg-muted)" }}>Mở dự án để dùng Git &amp; Diff.</div>
        ) : !gitInfo?.is_repo ? (
          <div style={{ padding: 12, color: "var(--fg-muted)" }}>
            Thư mục hiện tại chưa phải Git repository.
          </div>
        ) : (
          <>
            {/* Commit box */}
            <div style={{ padding: 10, display: "flex", flexDirection: "column", gap: 6 }}>
              <textarea
                className="vs-textarea"
                rows={2}
                placeholder="Message (Ctrl+Enter để commit)..."
                value={message}
                onChange={(e) => setMessage(e.target.value)}
                onKeyDown={(e) => {
                  if (e.ctrlKey && e.key === "Enter") handleCommit();
                }}
              />
              <button
                className="vs-btn"
                style={{ width: "100%" }}
                disabled={busy || !message.trim()}
                onClick={handleCommit}
              >
                <Check size={14} />
                Commit {gitStatus.staged.length > 0 ? `(${gitStatus.staged.length})` : "(All)"}
              </button>

              {(gitInfo.ahead > 0 || gitInfo.behind > 0) && (
                <div style={{ display: "flex", gap: 6 }}>
                  {gitInfo.behind > 0 && (
                    <button
                      className="vs-btn-secondary"
                      style={{ flex: 1, justifyContent: "center" }}
                      disabled={busy}
                      onClick={() => runGitAction(() => api.gitPull(workspaceRoot))}
                    >
                      <ArrowDownToLine size={12} /> Pull ({gitInfo.behind})
                    </button>
                  )}
                  {gitInfo.ahead > 0 && (
                    <button
                      className="vs-btn-secondary"
                      style={{ flex: 1, justifyContent: "center" }}
                      disabled={busy}
                      onClick={() => runGitAction(() => api.gitPush(workspaceRoot))}
                    >
                      <ArrowUpFromLine size={12} /> Push ({gitInfo.ahead})
                    </button>
                  )}
                </div>
              )}

              {/* Git Diff Target Dropdown */}
              <div style={{ display: "flex", alignItems: "center", gap: 6, marginTop: 2 }}>
                <FileDiff size={13} color="var(--accent)" style={{ flexShrink: 0 }} />
                <select
                  className="vs-input"
                  style={{ fontSize: 12, padding: "3px 6px" }}
                  value={diffScope}
                  onChange={(e) => {
                    setDiffScope(e.target.value);
                    setOpenChanges(true);
                  }}
                  title="Chọn phạm vi Git Diff"
                >
                  <option value="working" style={{ background: "#15232d", color: "#fff" }}>
                    Git Diff: Working Changes ({gitStatus.staged.length + gitStatus.unstaged.length})
                  </option>
                  {gitBranches.map((b) => (
                    <option
                      key={b.name}
                      value={`branch:${b.name}`}
                      style={{ background: "#15232d", color: "#fff" }}
                    >
                      Diff vs nhánh: {b.name}
                    </option>
                  ))}
                </select>
              </div>
            </div>

            {/* Mode A: Branch Compare Diff Tree */}
            {activeBaseBranch ? (
              <div style={{ borderTop: "1px solid var(--border-subtle)" }}>
                <div className="section-header" onClick={() => setOpenChanges((v) => !v)}>
                  <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                    {openChanges ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                    Diff vs {activeBaseBranch} ({branchDiffFiles.length})
                  </span>
                  <button
                    className="icon-btn"
                    style={{ width: 20, height: 20 }}
                    title="Quay lại Working Changes"
                    onClick={(e) => {
                      e.stopPropagation();
                      setDiffScope("working");
                    }}
                  >
                    <Undo2 size={12} />
                  </button>
                </div>
                {openChanges &&
                  (loadingBranchDiff ? (
                    <div style={{ padding: "8px 12px", color: "var(--fg-muted)", fontSize: 12 }}>
                      Đang so sánh nhánh...
                    </div>
                  ) : branchDiffFiles.length === 0 ? (
                    <div style={{ padding: "8px 12px", color: "var(--fg-muted)", fontSize: 12 }}>
                      Không có khác biệt so với {activeBaseBranch}.
                    </div>
                  ) : (
                    <GitFileTree
                      items={branchDiffFiles}
                      renderFileRow={(f, name, depth) => (
                        <div
                          key={`bdiff:${f.path}`}
                          className="tree-row"
                          style={{ paddingLeft: 22 + depth * 12 }}
                          onClick={() => openDiff(f.path, "branch", activeBaseBranch, f.old_path)}
                          title={`Diff ${f.path} vs ${activeBaseBranch}`}
                        >
                          <FileIcon name={name} size={14} />
                          <span className="tree-name">{name}</span>
                          <FileDiff size={12} style={{ opacity: 0.7, flexShrink: 0 }} />
                          <span className={`git-badge git-${f.status}`}>{f.status}</span>
                        </div>
                      )}
                    />
                  ))}
              </div>
            ) : (
              <>
                {/* Staged Changes */}
                {gitStatus.staged.length > 0 && (
                  <div style={{ borderTop: "1px solid var(--border-subtle)" }}>
                    <div className="section-header" onClick={() => setOpenStaged((v) => !v)}>
                      <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                        {openStaged ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                        Staged Changes ({gitStatus.staged.length})
                      </span>
                      <button
                        className="icon-btn"
                        style={{ width: 20, height: 20 }}
                        title="Unstage All"
                        onClick={(e) => {
                          e.stopPropagation();
                          runGitAction(() => api.gitUnstage(workspaceRoot, []));
                        }}
                      >
                        <Minus size={12} />
                      </button>
                    </div>
                    {openStaged &&
                      (viewAsTree ? (
                        <GitFileTree
                          items={gitStatus.staged}
                          renderFileRow={(item, name, depth) => renderEntry(item, name, depth)}
                          renderDirActions={(paths) => (
                            <button
                              className="icon-btn"
                              style={{ width: 20, height: 20 }}
                              title="Unstage thư mục này"
                              onClick={() => runGitAction(() => api.gitUnstage(workspaceRoot, paths))}
                            >
                              <Minus size={12} />
                            </button>
                          )}
                        />
                      ) : (
                        gitStatus.staged.map((item) => renderEntry(item))
                      ))}
                  </div>
                )}

                {/* Working Changes */}
                <div style={{ borderTop: "1px solid var(--border-subtle)" }}>
                  <div className="section-header" onClick={() => setOpenChanges((v) => !v)}>
                    <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                      {openChanges ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                      Changes ({gitStatus.unstaged.length})
                    </span>
                    {gitStatus.unstaged.length > 0 && (
                      <button
                        className="icon-btn"
                        style={{ width: 20, height: 20 }}
                        title="Stage All"
                        onClick={(e) => {
                          e.stopPropagation();
                          runGitAction(() => api.gitStage(workspaceRoot, []));
                        }}
                      >
                        <Plus size={12} />
                      </button>
                    )}
                  </div>
                  {openChanges &&
                    (gitStatus.unstaged.length === 0 ? (
                      <div style={{ padding: "8px 12px", color: "var(--fg-muted)", fontSize: 12 }}>
                        Không có file thay đổi.
                      </div>
                    ) : viewAsTree ? (
                      <GitFileTree
                        items={gitStatus.unstaged}
                        renderFileRow={(item, name, depth) => renderEntry(item, name, depth)}
                        renderDirActions={(paths) => (
                          <button
                            className="icon-btn"
                            style={{ width: 20, height: 20 }}
                            title="Stage thư mục này"
                            onClick={() => runGitAction(() => api.gitStage(workspaceRoot, paths))}
                          >
                            <Plus size={12} />
                          </button>
                        )}
                      />
                    ) : (
                      gitStatus.unstaged.map((item) => renderEntry(item))
                    ))}
                </div>
              </>
            )}

            {/* Collapsible BRANCHES section */}
            <div style={{ borderTop: "1px solid var(--border-subtle)", marginTop: 4 }}>
              <div className="section-header" onClick={() => setOpenBranches((v) => !v)}>
                <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                  {openBranches ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                  Branches ({gitBranches.length})
                </span>
                <button
                  className="icon-btn"
                  style={{ width: 20, height: 20 }}
                  title="Tạo nhánh mới"
                  onClick={(e) => {
                    e.stopPropagation();
                    setOpenBranches(true);
                    setCreatingBranch(true);
                  }}
                >
                  <Plus size={12} />
                </button>
              </div>

              {openBranches && (
                <div>
                  {creatingBranch && (
                    <div style={{ padding: "6px 10px", background: "rgba(255,198,0,0.08)" }}>
                      <input
                        className="vs-input"
                        autoFocus
                        placeholder="Tên nhánh mới (Enter để tạo)..."
                        value={newBranchName}
                        onChange={(e) => setNewBranchName(e.target.value)}
                        onBlur={handleCreateBranch}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") handleCreateBranch();
                          if (e.key === "Escape") {
                            setCreatingBranch(false);
                            setNewBranchName("");
                          }
                        }}
                      />
                    </div>
                  )}

                  {localBranches.map((b) => (
                    <div
                      key={b.name}
                      className={`tree-row ${b.is_current ? "active" : ""}`}
                      style={{ paddingLeft: 12 }}
                      onClick={() => {
                        if (!b.is_current) {
                          runGitAction(
                            () => api.gitCheckout(workspaceRoot, b.name),
                            `Đã chuyển sang nhánh ${b.name}`
                          );
                        }
                      }}
                      title={b.is_current ? "Nhánh hiện tại" : `Click để checkout nhánh ${b.name}`}
                    >
                      <GitBranch size={13} color={b.is_current ? "var(--accent)" : "var(--fg-muted)"} />
                      <span className="tree-name" style={{ fontWeight: b.is_current ? 600 : 400 }}>
                        {b.name}
                      </span>
                      <div className="tree-row-actions">
                        <button
                          className="icon-btn"
                          style={{ width: 20, height: 20 }}
                          title={`So sánh Diff với ${b.name}`}
                          onClick={(e) => {
                            e.stopPropagation();
                            setDiffScope(`branch:${b.name}`);
                            setOpenChanges(true);
                          }}
                        >
                          <FileDiff size={12} />
                        </button>
                      </div>
                      {b.is_current && <Check size={13} color="var(--git-added)" style={{ flexShrink: 0 }} />}
                    </div>
                  ))}

                  {remoteBranches.length > 0 && (
                    <>
                      <div
                        style={{
                          padding: "4px 12px 2px",
                          fontSize: 10.5,
                          color: "var(--fg-muted)",
                          textTransform: "uppercase",
                        }}
                      >
                        Remote (GitHub)
                      </div>
                      {remoteBranches.map((b) => (
                        <div
                          key={b.name}
                          className="tree-row"
                          style={{ paddingLeft: 12 }}
                          onClick={() =>
                            runGitAction(
                              () => api.gitCheckout(workspaceRoot, b.name),
                              `Đã checkout ${b.name}`
                            )
                          }
                          title={`Click để checkout ${b.name}`}
                        >
                          <Globe size={12} color="var(--git-added)" style={{ flexShrink: 0 }} />
                          <span className="tree-name" style={{ fontSize: 12, color: "var(--fg)" }}>
                            {b.name}
                          </span>
                          <div className="tree-row-actions">
                            <button
                              className="icon-btn"
                              style={{ width: 20, height: 20 }}
                              title={`So sánh Diff với ${b.name}`}
                              onClick={(e) => {
                                e.stopPropagation();
                                setDiffScope(`branch:${b.name}`);
                                setOpenChanges(true);
                              }}
                            >
                              <FileDiff size={12} />
                            </button>
                          </div>
                        </div>
                      ))}
                    </>
                  )}
                </div>
              )}
            </div>

            {/* Collapsible GRAPH / GIT HISTORY section */}
            <div style={{ borderTop: "1px solid var(--border-subtle)", marginTop: 4 }}>
              <div className="section-header" onClick={() => setOpenGraph((v) => !v)}>
                <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                  {openGraph ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                  Graph / Git History ({gitCommits.length})
                </span>
                <div className="sidebar-actions" onClick={(e) => e.stopPropagation()}>
                  <button
                    className="icon-btn"
                    style={{ width: 20, height: 20 }}
                    title={allBranchesCommits ? "Đang xem tất cả nhánh (bấm để chỉ xem nhánh hiện tại)" : "Đang xem nhánh hiện tại (bấm để xem tất cả + origin)"}
                    onClick={() => loadCommits(!allBranchesCommits)}
                  >
                    <Globe size={12} color={allBranchesCommits ? "var(--accent)" : undefined} />
                  </button>
                  <button
                    className="icon-btn"
                    style={{ width: 20, height: 20 }}
                    title="Fetch commits mới từ GitHub"
                    disabled={busy || gitLoading}
                    onClick={() => runGitAction(() => api.gitFetch(workspaceRoot))}
                  >
                    <CloudDownload size={12} />
                  </button>
                </div>
              </div>

              {openGraph && (
                <div>
                  {gitLoading && (
                    <div style={{ padding: "8px 12px", color: "var(--fg-muted)", fontSize: 12 }}>
                      Đang tải Git History...
                    </div>
                  )}
                  {gitCommits.slice(0, 40).map((c) => {
                    const isOpen = expandedHash === c.hash;
                    const files = commitFilesMap[c.hash];
                    const isMerge = c.parents.length > 1;
                    return (
                      <div key={c.hash}>
                        <div
                          className={`commit-row ${isOpen ? "expanded" : ""}`}
                          onClick={() => toggleCommit(c.hash)}
                        >
                          <div style={{ display: "flex", alignItems: "center", gap: 5 }}>
                            {isOpen ? (
                              <ChevronDown size={12} style={{ flexShrink: 0 }} />
                            ) : (
                              <ChevronRight size={12} style={{ flexShrink: 0 }} />
                            )}
                            <GitCommitHorizontal
                              size={13}
                              color={isMerge ? "var(--git-renamed)" : "var(--accent)"}
                              style={{ flexShrink: 0 }}
                            />
                            <span
                              style={{
                                color: "var(--fg-bright)",
                                fontWeight: 500,
                                fontSize: 12,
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
                            <div style={{ marginTop: 3, paddingLeft: 18 }}>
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
                              marginTop: 2,
                              paddingLeft: 18,
                            }}
                          >
                            <span>{c.author}</span>
                            <span>
                              <code style={{ marginRight: 5 }}>{c.short_hash}</code>
                              {c.relative_date}
                            </span>
                          </div>
                        </div>

                        {isOpen && (
                          <div className="commit-files-box">
                            {!files ? (
                              <div style={{ padding: "4px 10px", fontSize: 11.5, color: "var(--fg-muted)" }}>
                                Đang tải file...
                              </div>
                            ) : files.length === 0 ? (
                              <div style={{ padding: "4px 10px", fontSize: 11.5, color: "var(--fg-muted)" }}>
                                Không có file đổi (merge commit).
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
                                    title={`Xem Diff ${f.path} (${c.short_hash})`}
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
                </div>
              )}
            </div>
          </>
        )}
      </div>
    </>
  );
}
