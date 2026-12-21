import { create } from "zustand";
import { open } from "@tauri-apps/plugin-dialog";
import { api, GitBranchItem, GitCommitItem, GitInfo, GitStatusResult } from "../lib/api";
import { detectLanguage, disposeAllModels, disposeFileModel } from "../lib/monacoSetup";

export type SidebarTab = "explorer" | "search" | "git" | "commits";
export type TerminalDock = "bottom" | "right";
export type TerminalTabsLayout = "vertical" | "horizontal";

export interface EditorTab {
  id: string;
  kind: "file" | "diff";
  title: string;
  subtitle?: string;
  path: string;
  language: string;
  content: string;
  savedContent: string;
  dirty: boolean;
  original?: string;
  modified?: string;
  originalLabel?: string;
  modifiedLabel?: string;
  diffMode?: "working" | "staged" | "commit" | "branch";
  commitHash?: string;
  revealLine?: number;
}

export interface ToastItem {
  id: number;
  message: string;
  kind: "info" | "success" | "error";
}

interface AppState {
  workspaceFolders: string[];
  workspaceRoot: string | null;
  recentWorkspaces: string[];
  sidebarTab: SidebarTab;
  sidebarOpen: boolean;
  terminalOpen: boolean;
  terminalDock: TerminalDock;
  terminalTabsLayout: TerminalTabsLayout;
  terminalRequest: { seq: number; cwd: string } | null;
  quickOpenVisible: boolean;
  diffSideBySide: boolean;

  tabs: EditorTab[];
  activeTabId: string | null;
  cursor: { line: number; column: number };

  gitInfo: GitInfo | null;
  gitStatus: GitStatusResult;
  gitBranches: GitBranchItem[];
  gitCommits: GitCommitItem[];
  gitLoading: boolean;
  allBranchesCommits: boolean;

  treeRefreshKey: number;
  toasts: ToastItem[];

  setSidebarTab: (tab: SidebarTab) => void;
  toggleSidebar: () => void;
  toggleTerminal: () => void;
  toggleTerminalDock: () => void;
  toggleTerminalTabsLayout: () => void;
  setTerminalOpen: (open: boolean) => void;
  openTerminalAt: (cwd: string) => void;
  setQuickOpenVisible: (v: boolean) => void;
  toggleDiffSideBySide: () => void;
  setCursor: (line: number, column: number) => void;
  pushToast: (message: string, kind?: "info" | "success" | "error") => void;
  dismissToast: (id: number) => void;

  pickAndOpenFolder: () => Promise<void>;
  pickAndAddFolder: () => Promise<void>;
  openWorkspace: (path: string) => Promise<void>;
  restoreWorkspaceFolders: (folders: string[]) => Promise<void>;
  addFolderToWorkspace: (path: string) => Promise<void>;
  removeFolderFromWorkspace: (path: string) => Promise<void>;
  setActiveFolder: (path: string) => Promise<void>;
  closeWorkspace: () => void;

  refreshTree: () => void;
  refreshGit: () => Promise<void>;
  loadCommits: (allBranches?: boolean) => Promise<void>;

  openFile: (fullPath: string, revealLine?: number) => Promise<void>;
  openDiff: (
    relPath: string,
    mode: "working" | "staged" | "commit" | "branch",
    commitHash?: string,
    oldPath?: string | null
  ) => Promise<void>;
  setActiveTab: (id: string) => void;
  closeTab: (id: string) => void;
  updateFileContent: (id: string, value: string) => void;
  saveTab: (id?: string) => Promise<void>;
}

const RECENT_KEY = "my-vscode.recent";
const FOLDERS_KEY = "my-vscode.workspaceFolders";
const TERM_DOCK_KEY = "my-vscode.termDock";
const TERM_TABS_LAYOUT_KEY = "my-vscode.termTabsLayout";

function loadTermDock(): TerminalDock {
  return localStorage.getItem(TERM_DOCK_KEY) === "right" ? "right" : "bottom";
}

function loadTermTabsLayout(): TerminalTabsLayout {
  return localStorage.getItem(TERM_TABS_LAYOUT_KEY) === "horizontal" ? "horizontal" : "vertical";
}

function loadJsonList(key: string): string[] {
  try {
    const raw = localStorage.getItem(key);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveJsonList(key: string, list: string[], max = 16) {
  try {
    localStorage.setItem(key, JSON.stringify(list.slice(0, max)));
  } catch {}
}

function normPath(p: string): string {
  return p.replace(/[\\/]+$/, "").toLowerCase();
}

function basename(p: string): string {
  return p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;
}

let toastSeq = 1;

export const useAppStore = create<AppState>((set, get) => ({
  workspaceFolders: loadJsonList(FOLDERS_KEY),
  workspaceRoot: null,
  recentWorkspaces: loadJsonList(RECENT_KEY),
  sidebarTab: "explorer",
  sidebarOpen: true,
  terminalOpen: false,
  terminalDock: loadTermDock(),
  terminalTabsLayout: loadTermTabsLayout(),
  terminalRequest: null,
  quickOpenVisible: false,
  diffSideBySide: true,

  tabs: [],
  activeTabId: null,
  cursor: { line: 1, column: 1 },

  gitInfo: null,
  gitStatus: { staged: [], unstaged: [] },
  gitBranches: [],
  gitCommits: [],
  gitLoading: false,
  allBranchesCommits: true,

  treeRefreshKey: 0,
  toasts: [],

  setSidebarTab: (tab) =>
    set((s) => ({
      sidebarTab: tab,
      sidebarOpen: s.sidebarTab === tab ? !s.sidebarOpen : true,
    })),

  toggleSidebar: () => set((s) => ({ sidebarOpen: !s.sidebarOpen })),
  toggleTerminal: () => set((s) => ({ terminalOpen: !s.terminalOpen })),
  toggleTerminalDock: () =>
    set((s) => {
      const next: TerminalDock = s.terminalDock === "bottom" ? "right" : "bottom";
      localStorage.setItem(TERM_DOCK_KEY, next);
      return { terminalDock: next };
    }),
  toggleTerminalTabsLayout: () =>
    set((s) => {
      const next: TerminalTabsLayout = s.terminalTabsLayout === "vertical" ? "horizontal" : "vertical";
      localStorage.setItem(TERM_TABS_LAYOUT_KEY, next);
      return { terminalTabsLayout: next };
    }),
  setTerminalOpen: (open) => set({ terminalOpen: open }),
  openTerminalAt: (cwd) =>
    set((s) => ({
      terminalOpen: true,
      terminalRequest: { seq: (s.terminalRequest?.seq ?? 0) + 1, cwd },
    })),
  setQuickOpenVisible: (v) => set({ quickOpenVisible: v }),
  toggleDiffSideBySide: () => set((s) => ({ diffSideBySide: !s.diffSideBySide })),
  setCursor: (line, column) => set({ cursor: { line, column } }),

  pushToast: (message, kind = "info") => {
    const id = toastSeq++;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { id, message, kind }] }));
    setTimeout(() => {
      set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
    }, 3600);
  },

  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),

  pickAndOpenFolder: async () => {
    const selected = await open({ directory: true, multiple: false, title: "Open Folder" });
    if (typeof selected === "string" && selected) {
      await get().openWorkspace(selected);
    }
  },

  pickAndAddFolder: async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Add Folder to Workspace",
    });
    if (typeof selected === "string" && selected) {
      await get().addFolderToWorkspace(selected);
    }
  },

  openWorkspace: async (path) => {
    disposeAllModels();
    const recent = [path, ...get().recentWorkspaces.filter((r) => normPath(r) !== normPath(path))].slice(0, 8);
    saveJsonList(RECENT_KEY, recent, 8);
    saveJsonList(FOLDERS_KEY, [path]);
    set({
      workspaceFolders: [path],
      workspaceRoot: path,
      recentWorkspaces: recent,
      tabs: [],
      activeTabId: null,
      sidebarOpen: true,
      treeRefreshKey: get().treeRefreshKey + 1,
    });
    await get().refreshGit();
    await get().loadCommits(get().allBranchesCommits);
  },

  restoreWorkspaceFolders: async (folders) => {
    if (folders.length === 0) return;
    set({
      workspaceFolders: folders,
      workspaceRoot: folders[0],
      sidebarOpen: true,
      treeRefreshKey: get().treeRefreshKey + 1,
    });
    await get().refreshGit();
    await get().loadCommits(get().allBranchesCommits);
  },

  addFolderToWorkspace: async (path) => {
    const current = get().workspaceFolders;
    if (current.some((f) => normPath(f) === normPath(path))) {
      get().pushToast(`Thư mục "${basename(path)}" đã có trong Workspace.`, "info");
      await get().setActiveFolder(path);
      return;
    }
    const nextFolders = [...current, path];
    const recent = [path, ...get().recentWorkspaces.filter((r) => normPath(r) !== normPath(path))].slice(0, 8);
    saveJsonList(RECENT_KEY, recent, 8);
    saveJsonList(FOLDERS_KEY, nextFolders);
    set({
      workspaceFolders: nextFolders,
      workspaceRoot: path,
      recentWorkspaces: recent,
      sidebarOpen: true,
      treeRefreshKey: get().treeRefreshKey + 1,
    });
    get().pushToast(`Đã thêm "${basename(path)}" vào Workspace`, "success");
    await get().refreshGit();
    await get().loadCommits(get().allBranchesCommits);
  },

  removeFolderFromWorkspace: async (path) => {
    const nextFolders = get().workspaceFolders.filter((f) => normPath(f) !== normPath(path));
    saveJsonList(FOLDERS_KEY, nextFolders);
    const prevRoot = get().workspaceRoot;
    const nextRoot =
      prevRoot && normPath(prevRoot) !== normPath(path) ? prevRoot : nextFolders[0] ?? null;
    set({
      workspaceFolders: nextFolders,
      workspaceRoot: nextRoot,
      treeRefreshKey: get().treeRefreshKey + 1,
      ...(nextRoot
        ? {}
        : { gitInfo: null, gitStatus: { staged: [], unstaged: [] }, gitCommits: [] }),
    });
    if (nextRoot) {
      await get().refreshGit();
      await get().loadCommits(get().allBranchesCommits);
    }
  },

  setActiveFolder: async (path) => {
    if (get().workspaceRoot && normPath(get().workspaceRoot!) === normPath(path)) return;
    set({ workspaceRoot: path });
    await get().refreshGit();
    await get().loadCommits(get().allBranchesCommits);
  },

  closeWorkspace: () => {
    disposeAllModels();
    saveJsonList(FOLDERS_KEY, []);
    set({
      workspaceFolders: [],
      workspaceRoot: null,
      tabs: [],
      activeTabId: null,
      gitInfo: null,
      gitStatus: { staged: [], unstaged: [] },
      gitCommits: [],
      treeRefreshKey: get().treeRefreshKey + 1,
    });
  },

  refreshTree: () => set((s) => ({ treeRefreshKey: s.treeRefreshKey + 1 })),

  refreshGit: async () => {
    const root = get().workspaceRoot;
    if (!root) return;
    try {
      const info = await api.gitInfo(root);
      if (!info.is_repo) {
        set({ gitInfo: info, gitStatus: { staged: [], unstaged: [] }, gitBranches: [], gitCommits: [] });
        return;
      }
      const [status, branches] = await Promise.all([
        api.gitStatus(root),
        api.gitBranches(root).catch(() => []),
      ]);
      set({ gitInfo: info, gitStatus: status, gitBranches: branches });
    } catch (e) {
      get().pushToast(String(e), "error");
    }
  },

  loadCommits: async (allBranches) => {
    const root = get().workspaceRoot;
    if (!root) return;
    const useAll = allBranches ?? get().allBranchesCommits;
    set({ gitLoading: true, allBranchesCommits: useAll });
    try {
      const info = get().gitInfo ?? (await api.gitInfo(root));
      if (!info.is_repo) {
        set({ gitCommits: [], gitLoading: false });
        return;
      }
      const commits = await api.gitCommits(root, 80, useAll);
      set({ gitCommits: commits, gitLoading: false });
    } catch {
      set({ gitCommits: [], gitLoading: false });
    }
  },

  openFile: async (fullPath, revealLine) => {
    // Auto-switch active workspace root if file belongs to one of the open folders
    const ownerFolder = get().workspaceFolders.find((f) =>
      normPath(fullPath).startsWith(normPath(f) + "\\") || normPath(fullPath).startsWith(normPath(f) + "/")
    );
    if (ownerFolder && (!get().workspaceRoot || normPath(get().workspaceRoot!) !== normPath(ownerFolder))) {
      get().setActiveFolder(ownerFolder);
    }

    const existing = get().tabs.find(
      (t) => t.kind === "file" && t.path.toLowerCase() === fullPath.toLowerCase()
    );
    if (existing) {
      set((s) => ({
        activeTabId: existing.id,
        tabs: revealLine
          ? s.tabs.map((t) => (t.id === existing.id ? { ...t, revealLine } : t))
          : s.tabs,
      }));
      return;
    }
    try {
      const content = await api.readFile(fullPath);
      const name = basename(fullPath);
      const id = `file:${fullPath}`;
      const tab: EditorTab = {
        id,
        kind: "file",
        title: name,
        path: fullPath,
        language: detectLanguage(name),
        content,
        savedContent: content,
        dirty: false,
        revealLine,
      };
      set((s) => ({ tabs: [...s.tabs, tab], activeTabId: id }));
    } catch (e) {
      get().pushToast(String(e), "error");
    }
  },

  openDiff: async (relPath, mode, commitHash, oldPath) => {
    const root = get().workspaceRoot;
    if (!root) return;
    const shortHash = commitHash ? commitHash.slice(0, 7) : "";
    const id = `diff:${mode}:${shortHash}:${root}:${relPath}`;
    try {
      const payload = await api.gitDiffFile(root, relPath, mode, commitHash, oldPath);
      const name = basename(relPath);
      const subtitle =
        mode === "working"
          ? "Working Tree"
          : mode === "staged"
            ? "Staged"
            : mode === "branch"
              ? `vs ${commitHash ?? "branch"}`
              : shortHash;
      const tab: EditorTab = {
        id,
        kind: "diff",
        title: `${name} (${subtitle})`,
        subtitle,
        path: relPath,
        language: detectLanguage(name),
        content: payload.modified,
        savedContent: payload.modified,
        dirty: false,
        original: payload.original,
        modified: payload.modified,
        originalLabel: payload.original_label,
        modifiedLabel: payload.modified_label,
        diffMode: mode,
        commitHash,
      };
      set((s) => {
        const exists = s.tabs.some((t) => t.id === id);
        return {
          tabs: exists ? s.tabs.map((t) => (t.id === id ? tab : t)) : [...s.tabs, tab],
          activeTabId: id,
        };
      });
    } catch (e) {
      get().pushToast(`Không thể mở Diff: ${e}`, "error");
    }
  },

  setActiveTab: (id) => set({ activeTabId: id }),

  closeTab: (id) =>
    set((s) => {
      const idx = s.tabs.findIndex((t) => t.id === id);
      if (idx === -1) return s;
      const closing = s.tabs[idx];
      if (closing.kind === "file") {
        setTimeout(() => disposeFileModel(closing.path), 0);
      }
      const nextTabs = s.tabs.filter((t) => t.id !== id);
      let nextActive = s.activeTabId;
      if (s.activeTabId === id) {
        nextActive = nextTabs[Math.min(idx, nextTabs.length - 1)]?.id ?? null;
      }
      return { tabs: nextTabs, activeTabId: nextActive };
    }),

  updateFileContent: (id, value) =>
    set((s) => ({
      tabs: s.tabs.map((t) =>
        t.id === id ? { ...t, content: value, dirty: value !== t.savedContent } : t
      ),
    })),

  saveTab: async (targetId) => {
    const id = targetId ?? get().activeTabId;
    if (!id) return;
    const tab = get().tabs.find((t) => t.id === id);
    if (!tab || tab.kind !== "file") return;
    try {
      await api.writeFile(tab.path, tab.content);
      set((s) => ({
        tabs: s.tabs.map((t) =>
          t.id === id ? { ...t, savedContent: t.content, dirty: false } : t
        ),
      }));
      get().refreshGit();
    } catch (e) {
      get().pushToast(`Lưu thất bại: ${e}`, "error");
    }
  },
}));
