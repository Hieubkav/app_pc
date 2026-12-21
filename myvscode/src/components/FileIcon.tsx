import {
  File,
  FileCode2,
  FileJson,
  FileText,
  Folder,
  FolderOpen,
  Database,
  Settings,
  Image,
} from "lucide-react";

interface Props {
  name: string;
  isDir?: boolean;
  isOpen?: boolean;
  size?: number;
}

export function FileIcon({ name, isDir, isOpen, size = 15 }: Props) {
  if (isDir) {
    return isOpen ? (
      <FolderOpen size={size} color="#dcb67a" style={{ flexShrink: 0 }} />
    ) : (
      <Folder size={size} color="#dcb67a" style={{ flexShrink: 0 }} />
    );
  }
  const lower = name.toLowerCase();
  const ext = lower.split(".").pop() ?? "";

  if (ext === "ts" || ext === "tsx") return <FileCode2 size={size} color="#3178c6" style={{ flexShrink: 0 }} />;
  if (ext === "js" || ext === "jsx" || ext === "mjs") return <FileCode2 size={size} color="#f7df1e" style={{ flexShrink: 0 }} />;
  if (ext === "php") return <FileCode2 size={size} color="#8993be" style={{ flexShrink: 0 }} />;
  if (ext === "rs") return <FileCode2 size={size} color="#dea584" style={{ flexShrink: 0 }} />;
  if (ext === "json" || ext === "jsonc") return <FileJson size={size} color="#cbcb41" style={{ flexShrink: 0 }} />;
  if (ext === "css" || ext === "scss") return <FileCode2 size={size} color="#42a5f5" style={{ flexShrink: 0 }} />;
  if (ext === "html" || ext === "htm" || ext === "vue") return <FileCode2 size={size} color="#e44d26" style={{ flexShrink: 0 }} />;
  if (ext === "sql" || ext === "prisma") return <Database size={size} color="#4fc1ff" style={{ flexShrink: 0 }} />;
  if (ext === "md" || ext === "mdx" || ext === "txt") return <FileText size={size} color="#9cdcfe" style={{ flexShrink: 0 }} />;
  if (ext === "env" || ext === "toml" || ext === "yml" || ext === "yaml" || lower.includes("config")) {
    return <Settings size={size} color="#a0a0a0" style={{ flexShrink: 0 }} />;
  }
  if (["png", "jpg", "jpeg", "svg", "gif", "webp", "ico"].includes(ext)) {
    return <Image size={size} color="#c586c0" style={{ flexShrink: 0 }} />;
  }
  return <File size={size} color="#9ca3af" style={{ flexShrink: 0 }} />;
}
