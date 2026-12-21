import { useEffect, useMemo, useState } from "react";
import {
  ChevronRight,
  ChevronDown,
  FilePlus,
  FolderPlus,
  RefreshCw,
  Trash2,
  Pencil,
  FolderOpen,
  X,
  TerminalSquare,
  Copy,
} from "lucide-react";
import { api, DirEntryItem } from "../lib/api";
import { useAppStore } from "../store/useAppStore";
import { FileIcon } from "./FileIcon";

interface ContextMenuState {
  x: number;
  y: number;
  path: string;
  dirPath: string;
  name: string;
  isDir: boolean;
  isRoot: boolean;
}

interface TreeNodeProps {
  entry: DirEntryItem;
  depth: number;
  rootPath: string;
  gitStatusMap: Map<string, string>;
  refreshKey: number;
  onStartCreate: (parentDir: string, isDir: boolean) => void;
  onContextMenu: (menu: ContextMenuState) => void;
}

function parentOf(p: string): string {
  const norm = p.replace(/[\\/]+$/, "");
  const idx = Math.max(norm.lastIndexOf("\\"), norm.lastIndexOf("/"));
  return idx > 0 ? norm.slice(0, idx) : norm;
}

function TreeNode({
  entry,
  depth,
  rootPath,
  gitStatusMap,
  refreshKey,
  onStartCreate,
  onContextMenu,
}: TreeNodeProps) {
  const { openFile, activeTabId, tabs, refreshTree, pushToast } = useAppStore();
  const [expanded, setExpanded] = useState(false);
  const [children, setChildren] = useState<DirEntryItem[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const [renameVal, setRenameVal] = useState(entry.name);

  const relPath = useMemo(() => {
    const normRoot = rootPath.replace(/[\\/]+$/, "").replace(/\\/g, "/");
    const normFull = entry.path.replace(/\\/g, "/");
    return normFull.startsWith(normRoot + "/")
      ? normFull.slice(normRoot.length + 1)
      : entry.name;
  }, [entry.path, entry.name, rootPath]);

  const gitFlag = gitStatusMap.get(relPath);
  const activeTab = tabs.find((t) => t.id === activeTabId);
  const isActive =
    activeTab?.kind === "file" && activeTab.path.toLowerCase() === entry.path.toLowerCase();

  useEffect(() => {
    if (expanded && entry.is_dir) {
      api
        .listDir(entry.path)
        .then((items) => {
          setChildren(items);
          setLoaded(true);
        })
        .catch(() => {});
    }
  }, [expanded, entry.is_dir, entry.path, refreshKey]);

  const handleClick = async () => {
    if (entry.is_dir) {
      const next = !expanded;
      setExpanded(next);
      if (next && !loaded) {
        try {
          const items = await api.listDir(entry.path);
          setChildren(items);
          setLoaded(true);
        } catch (e) {
          pushToast(String(e), "error");
        }
      }
    } else {
      openFile(entry.path);
    }
  };

  const handleRenameSubmit = async () => {
    setRenaming(false);
    const trimmed = renameVal.trim();
    if (!trimmed || trimmed === entry.name) return;
    try {
      await api.renameEntry(entry.path, trimmed);
      refreshTree();
    } catch (e) {
      pushToast(String(e), "error");
    }
  };

  const handleDelete = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await api.deleteEntry(entry.path);
      refreshTree();
      pushToast(`Đã xóa ${entry.name}`, "info");
    } catch (err) {
      pushToast(String(err), "error");
    }
  };

  return (
    <div>
      <div
        className={`tree-row ${isActive ? "active" : ""}`}
        style={{ paddingLeft: 10 + depth * 14 }}
        onClick={handleClick}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onContextMenu({
            x: e.clientX,
            y: e.clientY,
            path: entry.path,
            dirPath: entry.is_dir ? entry.path : parentOf(entry.path),
            name: entry.name,
            isDir: entry.is_dir,
            isRoot: false,
          });
        }}
      >
        {entry.is_dir ? (
          expanded ? (
            <ChevronDown size={14} style={{ flexShrink: 0, opacity: 0.8 }} />
          ) : (
            <ChevronRight size={14} style={{ flexShrink: 0, opacity: 0.8 }} />
          )
        ) : (
          <span style={{ width: 14, flexShrink: 0 }} />
        )}

        <FileIcon name={entry.name} isDir={entry.is_dir} isOpen={expanded} />

        {renaming ? (
          <input
            className="vs-input"
            style={{ height: 20, padding: "0 4px", fontSize: 12 }}
            value={renameVal}
            autoFocus
            onClick={(e) => e.stopPropagation()}
            onChange={(e) => setRenameVal(e.target.value)}
            onBlur={handleRenameSubmit}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleRenameSubmit();
              if (e.key === "Escape") setRenaming(false);
            }}
          />
        ) : (
          <span className={`tree-name ${gitFlag ? `git-${gitFlag}` : ""}`}>{entry.name}</span>
        )}

        {gitFlag && !renaming && <span className={`git-badge git-${gitFlag}`}>{gitFlag}</span>}

        {!renaming && (
          <div className="tree-row-actions">
            {entry.is_dir && (
              <>
                <button
                  className="icon-btn"
                  style={{ width: 19, height: 19 }}
                  title="Tạo file mới"
                  onClick={(e) => {
                    e.stopPropagation();
                    setExpanded(true);
                    onStartCreate(entry.path, false);
                  }}
                >
                  <FilePlus size={12} />
                </button>
                <button
                  className="icon-btn"
                  style={{ width: 19, height: 19 }}
                  title="Tạo thư mục mới"
                  onClick={(e) => {
                    e.stopPropagation();
                    setExpanded(true);
                    onStartCreate(entry.path, true);
                  }}
                >
                  <FolderPlus size={12} />
                </button>
              </>
            )}
            <button
              className="icon-btn"
              style={{ width: 19, height: 19 }}
              title="Đổi tên"
              onClick={(e) => {
                e.stopPropagation();
                setRenameVal(entry.name);
                setRenaming(true);
              }}
            >
              <Pencil size={12} />
            </button>
            <button
              className="icon-btn"
              style={{ width: 19, height: 19 }}
              title="Xóa"
              onClick={handleDelete}
            >
              <Trash2 size={12} />
            </button>
          </div>
        )}
      </div>

      {entry.is_dir && expanded && (
        <div>
          {children.map((child) => (
            <TreeNode
              key={child.path}
              entry={child}
              depth={depth + 1}
              rootPath={rootPath}
              gitStatusMap={gitStatusMap}
              refreshKey={refreshKey}
              onStartCreate={onStartCreate}
              onContextMenu={onContextMenu}
            />
          ))}
        </div>
      )}
    </div>
  );
}

interface WorkspaceRootSectionProps {
  folderPath: string;
  isActiveRoot: boolean;
  multiRoot: boolean;
  gitStatusMap: Map<string, string>;
  refreshKey: number;
  onStartCreate: (parentDir: string, isDir: boolean) => void;
  onContextMenu: (menu: ContextMenuState) => void;
}

function WorkspaceRootSection({
  folderPath,
  isActiveRoot,
  multiRoot,
  gitStatusMap,
  refreshKey,
  onStartCreate,
  onContextMenu,
}: WorkspaceRootSectionProps) {
  const { setActiveFolder, removeFolderFromWorkspace, pushToast } = useAppStore();
  const [expanded, setExpanded] = useState(true);
  const [entries, setEntries] = useState<DirEntryItem[]>([]);

  useEffect(() => {
    if (!expanded) return;
    api
      .listDir(folderPath)
      .then(setEntries)
      .catch((e) => pushToast(String(e), "error"));
  }, [folderPath, expanded, refreshKey, pushToast]);

  const folderName = folderPath.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || folderPath;

  return (
    <div style={{ borderBottom: multiRoot ? "1px solid var(--border-subtle)" : "none" }}>
      <div
        className="section-header"
        style={{
          color: isActiveRoot ? "var(--fg-bright)" : "var(--fg)",
          background: multiRoot && isActiveRoot ? "rgba(0, 122, 204, 0.14)" : undefined,
        }}
        onClick={() => {
          setExpanded((v) => !v);
          setActiveFolder(folderPath);
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onContextMenu({
            x: e.clientX,
            y: e.clientY,
            path: folderPath,
            dirPath: folderPath,
            name: folderName,
            isDir: true,
            isRoot: true,
          });
        }}
        title={folderPath}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 4, overflow: "hidden" }}>
          {expanded ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
          <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
            {folderName}
          </span>
        </div>

        <div className="sidebar-actions" onClick={(e) => e.stopPropagation()}>
          <button
            className="icon-btn"
            style={{ width: 20, height: 20 }}
            title="File mới"
            onClick={() => {
              setExpanded(true);
              onStartCreate(folderPath, false);
            }}
          >
            <FilePlus size={12} />
          </button>
          <button
            className="icon-btn"
            style={{ width: 20, height: 20 }}
            title="Thư mục mới"
            onClick={() => {
              setExpanded(true);
              onStartCreate(folderPath, true);
            }}
          >
            <FolderPlus size={12} />
          </button>
          <button
            className="icon-btn"
            style={{ width: 20, height: 20 }}
            title="Gỡ thư mục khỏi Workspace"
            onClick={() => removeFolderFromWorkspace(folderPath)}
          >
            <X size={12} />
          </button>
        </div>
      </div>

      {expanded &&
        entries.map((entry) => (
          <TreeNode
            key={entry.path}
            entry={entry}
            depth={0}
            rootPath={folderPath}
            gitStatusMap={isActiveRoot ? gitStatusMap : new Map()}
            refreshKey={refreshKey}
            onStartCreate={onStartCreate}
            onContextMenu={onContextMenu}
          />
        ))}
    </div>
  );
}

export function ExplorerPanel() {
  const {
    workspaceFolders,
    workspaceRoot,
    pickAndOpenFolder,
    pickAndAddFolder,
    removeFolderFromWorkspace,
    openTerminalAt,
    gitStatus,
    treeRefreshKey,
    refreshTree,
    openFile,
    pushToast,
  } = useAppStore();

  const [creating, setCreating] = useState<{ parent: string; isDir: boolean } | null>(null);
  const [newName, setNewName] = useState("");
  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);

  useEffect(() => {
    if (!ctxMenu) return;
    const close = () => setCtxMenu(null);
    window.addEventListener("mousedown", close);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("blur", close);
    };
  }, [ctxMenu]);

  const gitStatusMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const s of gitStatus.staged) map.set(s.path.replace(/\\/g, "/"), s.status);
    for (const u of gitStatus.unstaged) map.set(u.path.replace(/\\/g, "/"), u.status);
    return map;
  }, [gitStatus]);

  const submitCreate = async () => {
    if (!creating) return;
    const trimmed = newName.trim();
    const target = creating;
    setCreating(null);
    setNewName("");
    if (!trimmed) return;
    try {
      const createdPath = await api.createEntry(target.parent, trimmed, target.isDir);
      refreshTree();
      if (!target.isDir) {
        openFile(createdPath);
      }
    } catch (e) {
      pushToast(String(e), "error");
    }
  };

  return (
    <>
      <div className="sidebar-header">
        <span>Explorer</span>
        <div className="sidebar-actions">
          <button className="icon-btn" title="Add Folder to Workspace..." onClick={pickAndAddFolder}>
            <FolderPlus size={14} />
          </button>
          {workspaceFolders.length > 0 && (
            <button className="icon-btn" title="Làm mới" onClick={refreshTree}>
              <RefreshCw size={13} />
            </button>
          )}
        </div>
      </div>

      <div className="sidebar-body">
        {workspaceFolders.length === 0 ? (
          <div style={{ padding: 14, display: "flex", flexDirection: "column", gap: 8 }}>
            <div style={{ color: "var(--fg-muted)", fontSize: 12.5 }}>
              Chưa mở thư mục dự án nào.
            </div>
            <button className="vs-btn" onClick={pickAndOpenFolder}>
              <FolderOpen size={14} />
              Open Folder
            </button>
            <button
              className="vs-btn-secondary"
              style={{ justifyContent: "center" }}
              onClick={pickAndAddFolder}
            >
              <FolderPlus size={14} />
              Add Folder to Workspace
            </button>
          </div>
        ) : (
          <div>
            {creating && (
              <div style={{ padding: "6px 10px", background: "rgba(255,198,0,0.08)" }}>
                <div style={{ fontSize: 11, color: "var(--fg-muted)", marginBottom: 4 }}>
                  {creating.isDir ? "Tên thư mục mới:" : "Tên file mới:"}
                </div>
                <input
                  className="vs-input"
                  value={newName}
                  autoFocus
                  placeholder={creating.isDir ? "folder-name" : "index.ts"}
                  onChange={(e) => setNewName(e.target.value)}
                  onBlur={submitCreate}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") submitCreate();
                    if (e.key === "Escape") {
                      setCreating(null);
                      setNewName("");
                    }
                  }}
                />
              </div>
            )}

            {workspaceFolders.map((folder) => (
              <WorkspaceRootSection
                key={folder}
                folderPath={folder}
                isActiveRoot={
                  !!workspaceRoot &&
                  workspaceRoot.replace(/[\\/]+$/, "").toLowerCase() ===
                    folder.replace(/[\\/]+$/, "").toLowerCase()
                }
                multiRoot={workspaceFolders.length > 1}
                gitStatusMap={gitStatusMap}
                refreshKey={treeRefreshKey}
                onStartCreate={(parent, isDir) => {
                  setCreating({ parent, isDir });
                  setNewName("");
                }}
                onContextMenu={setCtxMenu}
              />
            ))}
          </div>
        )}
      </div>

      {ctxMenu && (
        <div
          className="menu-dropdown"
          style={{
            position: "fixed",
            top: Math.min(ctxMenu.y, window.innerHeight - 210),
            left: Math.min(ctxMenu.x, window.innerWidth - 230),
            minWidth: 215,
            zIndex: 1200,
          }}
          onMouseDown={(e) => e.stopPropagation()}
        >
          <button
            className="menu-item"
            onClick={() => {
              const dir = ctxMenu.dirPath;
              setCtxMenu(null);
              openTerminalAt(dir);
            }}
          >
            <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <TerminalSquare size={13} color="var(--accent)" />
              <strong>Open Terminal</strong>
            </span>
          </button>

          <div className="menu-sep" />

          {ctxMenu.isDir && (
            <>
              <button
                className="menu-item"
                onClick={() => {
                  const dir = ctxMenu.path;
                  setCtxMenu(null);
                  setCreating({ parent: dir, isDir: false });
                  setNewName("");
                }}
              >
                <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <FilePlus size={13} /> New File...
                </span>
              </button>
              <button
                className="menu-item"
                onClick={() => {
                  const dir = ctxMenu.path;
                  setCtxMenu(null);
                  setCreating({ parent: dir, isDir: true });
                  setNewName("");
                }}
              >
                <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
                  <FolderPlus size={13} /> New Folder...
                </span>
              </button>
              <div className="menu-sep" />
            </>
          )}

          <button
            className="menu-item"
            onClick={() => {
              const p = ctxMenu.path;
              setCtxMenu(null);
              navigator.clipboard.writeText(p).catch(() => {});
              pushToast("Đã copy đường dẫn", "info");
            }}
          >
            <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <Copy size={13} /> Copy Path
            </span>
          </button>

          {ctxMenu.isRoot ? (
            <button
              className="menu-item"
              onClick={() => {
                const p = ctxMenu.path;
                setCtxMenu(null);
                removeFolderFromWorkspace(p);
              }}
            >
              <span style={{ display: "flex", alignItems: "center", gap: 8, color: "var(--git-deleted)" }}>
                <X size={13} /> Remove Folder from Workspace
              </span>
            </button>
          ) : (
            <button
              className="menu-item"
              onClick={async () => {
                const p = ctxMenu.path;
                const name = ctxMenu.name;
                setCtxMenu(null);
                try {
                  await api.deleteEntry(p);
                  refreshTree();
                  pushToast(`Đã xóa ${name}`, "info");
                } catch (err) {
                  pushToast(String(err), "error");
                }
              }}
            >
              <span style={{ display: "flex", alignItems: "center", gap: 8, color: "var(--git-deleted)" }}>
                <Trash2 size={13} /> Delete
              </span>
            </button>
          )}
        </div>
      )}
    </>
  );
}
