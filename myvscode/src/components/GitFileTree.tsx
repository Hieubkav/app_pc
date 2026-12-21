import { useMemo, useState } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";
import { FileIcon } from "./FileIcon";

export interface GitTreeItem {
  path: string;
  status: string;
}

interface TreeDirNode<T extends GitTreeItem> {
  kind: "dir";
  name: string;
  fullDir: string;
  dirs: TreeDirNode<T>[];
  files: { name: string; item: T }[];
}

function buildCompactTree<T extends GitTreeItem>(items: T[]): TreeDirNode<T> {
  const root: TreeDirNode<T> = { kind: "dir", name: "", fullDir: "", dirs: [], files: [] };

  for (const item of items) {
    const parts = item.path.replace(/\\/g, "/").split("/").filter(Boolean);
    if (parts.length === 0) continue;
    let cur = root;
    for (let i = 0; i < parts.length - 1; i++) {
      const seg = parts[i];
      let next = cur.dirs.find((d) => d.name === seg);
      if (!next) {
        const fullDir = cur.fullDir ? `${cur.fullDir}/${seg}` : seg;
        next = { kind: "dir", name: seg, fullDir, dirs: [], files: [] };
        cur.dirs.push(next);
      }
      cur = next;
    }
    cur.files.push({ name: parts[parts.length - 1], item });
  }

  function compactAndSort(node: TreeDirNode<T>): TreeDirNode<T> {
    node.dirs = node.dirs.map(compactAndSort);
    node.dirs.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    node.files.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));

    // Compact single-child directory chains (VS Code compact folders)
    while (node.fullDir !== "" && node.files.length === 0 && node.dirs.length === 1) {
      const only = node.dirs[0];
      node = {
        kind: "dir",
        name: `${node.name}/${only.name}`,
        fullDir: only.fullDir,
        dirs: only.dirs,
        files: only.files,
      };
    }
    return node;
  }

  return compactAndSort(root);
}

function collectPaths<T extends GitTreeItem>(node: TreeDirNode<T>): string[] {
  const out = node.files.map((f) => f.item.path);
  for (const d of node.dirs) {
    out.push(...collectPaths(d));
  }
  return out;
}

interface GitFileTreeProps<T extends GitTreeItem> {
  items: T[];
  baseIndent?: number;
  renderFileRow: (item: T, fileName: string, depth: number) => React.ReactNode;
  renderDirActions?: (dirPaths: string[], dirName: string) => React.ReactNode;
}

export function GitFileTree<T extends GitTreeItem>({
  items,
  baseIndent = 8,
  renderFileRow,
  renderDirActions,
}: GitFileTreeProps<T>) {
  const tree = useMemo(() => buildCompactTree(items), [items]);
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});

  const toggleDir = (key: string) => {
    setCollapsed((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  const renderDir = (node: TreeDirNode<T>, depth: number) => {
    const isCollapsed = !!collapsed[node.fullDir];
    const dirPaths = renderDirActions ? collectPaths(node) : [];

    return (
      <div key={node.fullDir}>
        <div
          className="tree-row"
          style={{ paddingLeft: baseIndent + depth * 12 }}
          onClick={() => toggleDir(node.fullDir)}
          title={node.fullDir}
        >
          {isCollapsed ? (
            <ChevronRight size={13} style={{ flexShrink: 0, opacity: 0.8 }} />
          ) : (
            <ChevronDown size={13} style={{ flexShrink: 0, opacity: 0.8 }} />
          )}
          <FileIcon name={node.name} isDir isOpen={!isCollapsed} size={14} />
          <span className="tree-name" style={{ fontSize: 12.5, color: "var(--fg)" }}>
            {node.name}
          </span>
          {renderDirActions && (
            <div className="tree-row-actions" onClick={(e) => e.stopPropagation()}>
              {renderDirActions(dirPaths, node.name)}
            </div>
          )}
        </div>
        {!isCollapsed && (
          <div>
            {node.dirs.map((d) => renderDir(d, depth + 1))}
            {node.files.map((f) => renderFileRow(f.item, f.name, depth + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <div>
      {tree.dirs.map((d) => renderDir(d, 0))}
      {tree.files.map((f) => renderFileRow(f.item, f.name, 0))}
    </div>
  );
}
