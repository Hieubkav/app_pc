import { invoke } from "@tauri-apps/api/core";

export interface DirEntryItem {
  name: string;
  path: string;
  is_dir: boolean;
}

export interface FileSearchItem {
  name: string;
  rel_path: string;
  full_path: string;
}

export interface TextSearchHit {
  rel_path: string;
  full_path: string;
  line: number;
  preview: string;
}

export interface GitInfo {
  is_repo: boolean;
  branch: string;
  ahead: number;
  behind: number;
  remote_url: string;
  github_slug: string | null;
}

export interface GitStatusEntry {
  path: string;
  status: string;
  staged: boolean;
}

export interface GitStatusResult {
  staged: GitStatusEntry[];
  unstaged: GitStatusEntry[];
}

export interface GitDiffPayload {
  original: string;
  modified: string;
  original_label: string;
  modified_label: string;
}

export interface GitCommitItem {
  hash: string;
  short_hash: string;
  parents: string[];
  refs: string[];
  author: string;
  relative_date: string;
  iso_date: string;
  subject: string;
}

export interface GitCommitFile {
  status: string;
  path: string;
  old_path: string | null;
}

export interface GitBranchItem {
  name: string;
  is_current: boolean;
  is_remote: boolean;
}

export const api = {
  getStartupPath: () => invoke<string | null>("get_startup_path"),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
  listDir: (path: string) => invoke<DirEntryItem[]>("list_dir", { path }),
  readFile: (path: string) => invoke<string>("read_file", { path }),
  writeFile: (path: string, content: string) => invoke<void>("write_file", { path, content }),
  createEntry: (parent: string, name: string, isDir: boolean) =>
    invoke<string>("create_entry", { parent, name, isDir }),
  renameEntry: (oldPath: string, newName: string) =>
    invoke<string>("rename_entry", { oldPath, newName }),
  deleteEntry: (path: string) => invoke<void>("delete_entry", { path }),
  searchFiles: (root: string, query: string) => invoke<FileSearchItem[]>("search_files", { root, query }),
  searchText: (root: string, query: string) => invoke<TextSearchHit[]>("search_text", { root, query }),

  gitInfo: (root: string) => invoke<GitInfo>("git_info", { root }),
  gitStatus: (root: string) => invoke<GitStatusResult>("git_status", { root }),
  gitDiffFile: (
    root: string,
    relPath: string,
    mode: "working" | "staged" | "commit" | "branch",
    commitHash?: string,
    oldPath?: string | null
  ) =>
    invoke<GitDiffPayload>("git_diff_file", {
      root,
      relPath,
      mode,
      commitHash: commitHash ?? null,
      oldPath: oldPath ?? null,
    }),
  gitStage: (root: string, paths: string[]) => invoke<void>("git_stage", { root, paths }),
  gitUnstage: (root: string, paths: string[]) => invoke<void>("git_unstage", { root, paths }),
  gitDiscard: (root: string, relPath: string, untracked: boolean) =>
    invoke<void>("git_discard", { root, relPath, untracked }),
  gitCommit: (root: string, message: string) => invoke<string>("git_commit", { root, message }),
  gitCommits: (root: string, limit: number, allBranches: boolean) =>
    invoke<GitCommitItem[]>("git_commits", { root, limit, allBranches }),
  gitCommitFiles: (root: string, hash: string) => invoke<GitCommitFile[]>("git_commit_files", { root, hash }),
  gitFetch: (root: string) => invoke<string>("git_fetch", { root }),
  gitPull: (root: string) => invoke<string>("git_pull", { root }),
  gitPush: (root: string) => invoke<string>("git_push", { root }),
  gitBranches: (root: string) => invoke<GitBranchItem[]>("git_branches", { root }),
  gitCheckout: (root: string, branch: string) => invoke<string>("git_checkout", { root, branch }),
  gitCreateBranch: (root: string, name: string) => invoke<string>("git_create_branch", { root, name }),
  gitCompareBranch: (root: string, baseBranch: string) =>
    invoke<GitCommitFile[]>("git_compare_branch", { root, baseBranch }),

  terminalSpawn: (cwd: string | null, cols: number, rows: number) =>
    invoke<string>("terminal_spawn", { cwd, cols, rows }),
  terminalWrite: (id: string, data: string) => invoke<void>("terminal_write", { id, data }),
  terminalResize: (id: string, cols: number, rows: number) =>
    invoke<void>("terminal_resize", { id, cols, rows }),
  terminalKill: (id: string) => invoke<void>("terminal_kill", { id }),
};
