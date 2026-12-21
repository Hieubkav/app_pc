import { useEffect, useState } from "react";
import { api, FileSearchItem } from "../lib/api";
import { useAppStore } from "../store/useAppStore";
import { FileIcon } from "./FileIcon";

export function QuickOpenModal() {
  const { workspaceFolders, quickOpenVisible, setQuickOpenVisible, openFile } = useAppStore();
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<FileSearchItem[]>([]);
  const [selected, setSelected] = useState(0);

  const searchAll = async (q: string) => {
    if (workspaceFolders.length === 0) return [];
    const chunks = await Promise.all(
      workspaceFolders.map(async (folder) => {
        const prefix =
          workspaceFolders.length > 1
            ? `${folder.replace(/[\\/]+$/, "").split(/[\\/]/).pop()}/`
            : "";
        const res = await api.searchFiles(folder, q);
        return res.map((i) => ({ ...i, rel_path: `${prefix}${i.rel_path}` }));
      })
    );
    return chunks.flat().slice(0, 120);
  };

  useEffect(() => {
    if (!quickOpenVisible || workspaceFolders.length === 0) return;
    setQuery("");
    setSelected(0);
    searchAll("").then(setItems).catch(() => setItems([]));
  }, [quickOpenVisible, workspaceFolders]);

  useEffect(() => {
    if (!quickOpenVisible || workspaceFolders.length === 0) return;
    const t = window.setTimeout(() => {
      searchAll(query)
        .then((res) => {
          setItems(res);
          setSelected(0);
        })
        .catch(() => {});
    }, 90);
    return () => window.clearTimeout(t);
  }, [query, quickOpenVisible, workspaceFolders]);

  if (!quickOpenVisible) return null;

  const choose = (item?: FileSearchItem) => {
    if (!item) return;
    setQuickOpenVisible(false);
    openFile(item.full_path);
  };

  return (
    <div className="modal-backdrop" onClick={() => setQuickOpenVisible(false)}>
      <div className="quick-open-box" onClick={(e) => e.stopPropagation()}>
        <div style={{ padding: 8, borderBottom: "1px solid var(--border)" }}>
          <input
            className="vs-input"
            autoFocus
            placeholder={workspaceFolders.length > 0 ? "Gõ tên file để mở nhanh..." : "Hãy mở thư mục dự án trước..."}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape") setQuickOpenVisible(false);
              else if (e.key === "ArrowDown") {
                e.preventDefault();
                setSelected((s) => Math.min(s + 1, Math.max(0, items.length - 1)));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setSelected((s) => Math.max(s - 1, 0));
              } else if (e.key === "Enter") {
                e.preventDefault();
                choose(items[selected]);
              }
            }}
          />
        </div>
        <div className="quick-open-list">
          {items.length === 0 ? (
            <div style={{ padding: 14, color: "var(--fg-muted)", textAlign: "center" }}>
              Không tìm thấy file phù hợp
            </div>
          ) : (
            items.map((item, i) => (
              <div
                key={item.full_path}
                className={`quick-open-item ${i === selected ? "selected" : ""}`}
                onMouseEnter={() => setSelected(i)}
                onClick={() => choose(item)}
              >
                <FileIcon name={item.name} size={15} />
                <span style={{ fontWeight: 500 }}>{item.name}</span>
                <span
                  style={{
                    color: "var(--fg-muted)",
                    fontSize: 11.5,
                    marginLeft: "auto",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    whiteSpace: "nowrap",
                    maxWidth: 320,
                  }}
                >
                  {item.rel_path}
                </span>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
