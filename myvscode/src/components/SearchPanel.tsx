import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronRight, X } from "lucide-react";
import { api, FileSearchItem, TextSearchHit } from "../lib/api";
import { useAppStore } from "../store/useAppStore";
import { FileIcon } from "./FileIcon";

type SearchFilter = "all" | "files" | "text";

function HighlightMatch({ text, query }: { text: string; query: string }) {
  const q = query.trim();
  if (!q) return <>{text}</>;
  const idx = text.toLowerCase().indexOf(q.toLowerCase());
  if (idx === -1) return <>{text}</>;
  return (
    <>
      {text.slice(0, idx)}
      <mark
        style={{
          background: "rgba(255, 198, 0, 0.32)",
          color: "#ffffff",
          borderRadius: 2,
          padding: "0 1px",
        }}
      >
        {text.slice(idx, idx + q.length)}
      </mark>
      {text.slice(idx + q.length)}
    </>
  );
}

export function SearchPanel() {
  const { workspaceFolders, openFile } = useAppStore();
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<SearchFilter>("all");
  const [fileHits, setFileHits] = useState<FileSearchItem[]>([]);
  const [textHits, setTextHits] = useState<TextSearchHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [openFilesSec, setOpenFilesSec] = useState(true);
  const [openTextSec, setOpenTextSec] = useState(true);

  const reqSeqRef = useRef(0);

  useEffect(() => {
    const q = query.trim();
    if (workspaceFolders.length === 0 || !q) {
      reqSeqRef.current++;
      setFileHits([]);
      setTextHits([]);
      setLoading(false);
      return;
    }

    const seq = ++reqSeqRef.current;
    setLoading(true);

    const timer = window.setTimeout(async () => {
      try {
        const wantFiles = filter === "all" || filter === "files";
        const wantText = (filter === "all" || filter === "text") && q.length >= 2;

        const [filesRes, textRes] = await Promise.all([
          wantFiles
            ? Promise.all(
                workspaceFolders.map(async (folder) => {
                  const prefix =
                    workspaceFolders.length > 1
                      ? `${folder.replace(/[\\/]+$/, "").split(/[\\/]/).pop()}/`
                      : "";
                  const list = await api.searchFiles(folder, q);
                  return list.map((f) => ({ ...f, rel_path: `${prefix}${f.rel_path}` }));
                })
              ).then((chunks) => chunks.flat().slice(0, 80))
            : Promise.resolve([]),
          wantText
            ? Promise.all(
                workspaceFolders.map(async (folder) => {
                  const prefix =
                    workspaceFolders.length > 1
                      ? `${folder.replace(/[\\/]+$/, "").split(/[\\/]/).pop()}/`
                      : "";
                  const list = await api.searchText(folder, q);
                  return list.map((h) => ({ ...h, rel_path: `${prefix}${h.rel_path}` }));
                })
              ).then((chunks) => chunks.flat().slice(0, 150))
            : Promise.resolve([]),
        ]);

        if (reqSeqRef.current !== seq) return;
        setFileHits(filesRes);
        setTextHits(textRes);
      } catch {
        if (reqSeqRef.current !== seq) return;
        setFileHits([]);
        setTextHits([]);
      } finally {
        if (reqSeqRef.current === seq) setLoading(false);
      }
    }, 150);

    return () => window.clearTimeout(timer);
  }, [query, filter, workspaceFolders]);

  const q = query.trim();

  return (
    <>
      <div className="sidebar-header">
        <span>Search</span>
      </div>
      <div className="sidebar-body">
        <div style={{ padding: 10, display: "flex", flexDirection: "column", gap: 6 }}>
          <div style={{ position: "relative" }}>
            <input
              className="vs-input"
              autoFocus
              style={{ paddingRight: 26 }}
              placeholder="Gõ tên file hoặc nội dung cần tìm..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {query && (
              <button
                className="icon-btn"
                style={{
                  position: "absolute",
                  right: 3,
                  top: "50%",
                  transform: "translateY(-50%)",
                  width: 20,
                  height: 20,
                }}
                title="Xóa từ khóa"
                onClick={() => setQuery("")}
              >
                <X size={12} />
              </button>
            )}
          </div>

          <div style={{ display: "flex", gap: 4 }}>
            {(
              [
                ["all", "Tất cả"],
                ["files", "Tên file"],
                ["text", "Nội dung"],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                className={filter === k ? "vs-btn" : "vs-btn-secondary"}
                style={{ flex: 1, padding: "3px 6px", fontSize: 11 }}
                onClick={() => setFilter(k)}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {workspaceFolders.length === 0 && (
          <div style={{ padding: "4px 12px", color: "var(--fg-muted)", fontSize: 12 }}>
            Mở thư mục dự án để tìm kiếm.
          </div>
        )}

        {loading && (
          <div style={{ padding: "2px 12px 6px", color: "var(--fg-muted)", fontSize: 11.5 }}>
            Đang tìm...
          </div>
        )}

        {q && !loading && fileHits.length === 0 && textHits.length === 0 && (
          <div style={{ padding: "6px 12px", color: "var(--fg-muted)", fontSize: 12 }}>
            Không tìm thấy kết quả cho &quot;{q}&quot;.
          </div>
        )}

        {(filter === "all" || filter === "files") && fileHits.length > 0 && (
          <div style={{ borderTop: "1px solid var(--border-subtle)" }}>
            <div className="section-header" onClick={() => setOpenFilesSec((v) => !v)}>
              <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                {openFilesSec ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                Tên file ({fileHits.length})
              </span>
            </div>
            {openFilesSec &&
              fileHits.map((f) => (
                <div
                  key={f.full_path}
                  className="tree-row"
                  style={{ paddingLeft: 12 }}
                  onClick={() => openFile(f.full_path)}
                  title={f.rel_path}
                >
                  <FileIcon name={f.name} size={14} />
                  <span className="tree-name">
                    <span style={{ color: "var(--fg-bright)", fontWeight: 500 }}>
                      <HighlightMatch text={f.name} query={q} />
                    </span>
                    <span style={{ color: "var(--fg-muted)", fontSize: 11, marginLeft: 6 }}>
                      {f.rel_path}
                    </span>
                  </span>
                </div>
              ))}
          </div>
        )}

        {(filter === "all" || filter === "text") && (textHits.length > 0 || (q.length === 1 && filter === "text")) && (
          <div style={{ borderTop: "1px solid var(--border-subtle)" }}>
            <div className="section-header" onClick={() => setOpenTextSec((v) => !v)}>
              <span style={{ display: "flex", alignItems: "center", gap: 4 }}>
                {openTextSec ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
                Nội dung trong file ({textHits.length})
              </span>
            </div>
            {openTextSec &&
              (q.length === 1 ? (
                <div style={{ padding: "6px 12px", color: "var(--fg-muted)", fontSize: 11.5 }}>
                  Gõ từ 2 ký tự trở lên để tìm nội dung trong file.
                </div>
              ) : (
                textHits.map((h, i) => {
                  const name = h.rel_path.split("/").pop() || h.rel_path;
                  return (
                    <div
                      key={`${h.full_path}:${h.line}:${i}`}
                      className="commit-row"
                      onClick={() => openFile(h.full_path, h.line)}
                      title={`${h.rel_path}:${h.line}`}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: 5, fontSize: 12 }}>
                        <FileIcon name={name} size={13} />
                        <span style={{ color: "var(--fg-bright)", fontWeight: 500 }}>{name}</span>
                        <span style={{ color: "var(--accent)", fontSize: 11 }}>:{h.line}</span>
                      </div>
                      <div
                        style={{
                          fontSize: 11.5,
                          color: "var(--fg-muted)",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                          marginTop: 2,
                          fontFamily: "Consolas, monospace",
                        }}
                      >
                        <HighlightMatch text={h.preview} query={q} />
                      </div>
                    </div>
                  );
                })
              ))}
          </div>
        )}
      </div>
    </>
  );
}
