import { X, FileDiff } from "lucide-react";
import { useAppStore } from "../store/useAppStore";
import { FileIcon } from "./FileIcon";

export function EditorTabs() {
  const { tabs, activeTabId, setActiveTab, closeTab } = useAppStore();

  if (tabs.length === 0) return null;

  return (
    <div className="tabs-bar">
      {tabs.map((tab) => {
        const isActive = tab.id === activeTabId;
        return (
          <div
            key={tab.id}
            className={`editor-tab ${isActive ? "active" : ""}`}
            onClick={() => setActiveTab(tab.id)}
            onMouseDown={(e) => {
              if (e.button === 1) {
                e.preventDefault();
                closeTab(tab.id);
              }
            }}
            title={tab.path}
          >
            {tab.kind === "diff" ? (
              <FileDiff size={14} color="var(--git-modified)" style={{ flexShrink: 0 }} />
            ) : (
              <FileIcon name={tab.title} size={14} />
            )}
            <span>{tab.title}</span>
            {tab.dirty ? (
              <span
                className="tab-close"
                title="Chưa lưu (click để đóng)"
                onClick={(e) => {
                  e.stopPropagation();
                  closeTab(tab.id);
                }}
              >
                <span className="dirty-dot" />
              </span>
            ) : (
              <button
                className="tab-close"
                title="Đóng tab (Ctrl+W)"
                onClick={(e) => {
                  e.stopPropagation();
                  closeTab(tab.id);
                }}
              >
                <X size={13} />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
