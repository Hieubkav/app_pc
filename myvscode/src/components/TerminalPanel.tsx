import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import {
  Plus,
  Trash2,
  X,
  TerminalSquare,
  Columns2,
  PanelRight,
  PanelBottom,
  List,
  PanelTop,
} from "lucide-react";
import { api } from "../lib/api";
import { useAppStore } from "../store/useAppStore";

interface TermTab {
  key: string;
  title: string;
  cwd: string | null;
  ptyId: string | null;
}

interface SingleTerminalProps {
  tab: TermTab;
  visible: boolean;
  isFocused: boolean;
  cwd: string | null;
  onFocus: () => void;
  onPtyReady: (key: string, ptyId: string) => void;
}

const URL_REGEX = /https?:\/\/[^\s"'<>`)\]]+/g;

function SingleTerminal({ tab, visible, isFocused, cwd, onFocus, onPtyReady }: SingleTerminalProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const termRef = useRef<Terminal | null>(null);
  const fitRef = useRef<FitAddon | null>(null);
  const ptyIdRef = useRef<string | null>(null);

  useEffect(() => {
    const el = hostRef.current;
    if (!el) return;

    const term = new Terminal({
      fontFamily: "Consolas, 'Cascadia Code', monospace",
      fontSize: 13,
      scrollback: 1500,
      cursorBlink: true,
      allowProposedApi: true,
      theme: { background: "#122738", foreground: "#ffffff", cursor: "#ffc600" },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(el);
    fit.fit();

    // Register Ctrl+Click URL link provider (opens http:// & https:// in default browser)
    const linkProviderDisposable = term.registerLinkProvider({
      provideLinks(bufferLineNumber, callback) {
        const line = term.buffer.active.getLine(bufferLineNumber - 1);
        if (!line) {
          callback(undefined);
          return;
        }
        const text = line.translateToString(true);
        const links: {
          range: { start: { x: number; y: number }; end: { x: number; y: number } };
          text: string;
          activate: (event: MouseEvent, uri: string) => void;
        }[] = [];

        URL_REGEX.lastIndex = 0;
        let match: RegExpExecArray | null;
        while ((match = URL_REGEX.exec(text)) !== null) {
          const url = match[0].replace(/[.,;:!?]+$/, "");
          const startX = match.index + 1;
          const endX = match.index + url.length;
          links.push({
            range: {
              start: { x: startX, y: bufferLineNumber },
              end: { x: endX, y: bufferLineNumber },
            },
            text: url,
            activate(event, uri) {
              if (event.ctrlKey || event.metaKey) {
                api.openExternalUrl(uri).catch(() => {});
              }
            },
          });
        }
        callback(links.length > 0 ? links : undefined);
      },
    });

    termRef.current = term;
    fitRef.current = fit;

    let unlistenData: (() => void) | null = null;
    let unlistenExit: (() => void) | null = null;
    let disposed = false;

    (async () => {
      try {
        const id = await api.terminalSpawn(cwd, term.cols || 80, term.rows || 20);
        if (disposed) {
          api.terminalKill(id).catch(() => {});
          return;
        }
        ptyIdRef.current = id;
        onPtyReady(tab.key, id);

        unlistenData = await listen<{ id: string; data: string }>("terminal-data", (ev) => {
          if (ev.payload.id === id) {
            term.write(ev.payload.data);
          }
        });
        unlistenExit = await listen<{ id: string }>("terminal-exit", (ev) => {
          if (ev.payload.id === id) {
            term.writeln("\r\n\x1b[90m[Terminal exited]\x1b[0m");
          }
        });
      } catch (err) {
        term.writeln(`\x1b[31mKhông thể mở terminal: ${String(err)}\x1b[0m`);
      }
    })();

    const dataSub = term.onData((data) => {
      if (ptyIdRef.current) {
        api.terminalWrite(ptyIdRef.current, data).catch(() => {});
      }
    });

    const ro = new ResizeObserver(() => {
      if (!hostRef.current || hostRef.current.offsetWidth === 0 || hostRef.current.offsetHeight === 0) return;
      try {
        fit.fit();
        if (ptyIdRef.current) {
          api.terminalResize(ptyIdRef.current, term.cols, term.rows).catch(() => {});
        }
      } catch {}
    });
    ro.observe(el);

    return () => {
      disposed = true;
      ro.disconnect();
      linkProviderDisposable.dispose();
      dataSub.dispose();
      unlistenData?.();
      unlistenExit?.();
      if (ptyIdRef.current) {
        api.terminalKill(ptyIdRef.current).catch(() => {});
      }
      term.dispose();
    };
  }, []);

  useEffect(() => {
    if (visible && fitRef.current && termRef.current) {
      setTimeout(() => {
        try {
          fitRef.current?.fit();
          if (ptyIdRef.current && termRef.current) {
            api.terminalResize(ptyIdRef.current, termRef.current.cols, termRef.current.rows).catch(() => {});
          }
          if (isFocused) termRef.current?.focus();
        } catch {}
      }, 45);
    }
  }, [visible, isFocused]);

  return (
    <div
      ref={hostRef}
      onMouseDown={onFocus}
      style={{
        display: visible ? "block" : "none",
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        width: "100%",
        height: "100%",
        outline: isFocused ? "none" : undefined,
      }}
    />
  );
}

interface TerminalPanelProps {
  size: number;
}

export function TerminalPanel({ size }: TerminalPanelProps) {
  const {
    workspaceRoot,
    terminalOpen,
    terminalDock,
    terminalTabsLayout,
    terminalRequest,
    setTerminalOpen,
    toggleTerminalDock,
    toggleTerminalTabsLayout,
  } = useAppStore();

  const [tabs, setTabs] = useState<TermTab[]>([]);
  const [activeKey, setActiveKey] = useState<string>("");
  const [splitMode, setSplitMode] = useState(false);
  const [tabListWidth, setTabListWidth] = useState(200);
  const seqRef = useRef(1);
  const lastHandledReqRef = useRef(0);

  const addTab = (customCwd?: string | null) => {
    const num = seqRef.current++;
    const key = `term-${num}`;
    const targetCwd = customCwd ?? workspaceRoot;
    const folderLabel = targetCwd
      ? targetCwd.replace(/[\\/]+$/, "").split(/[\\/]/).pop()
      : null;
    const title = folderLabel ? `pwsh (${folderLabel})` : `pwsh ${num}`;
    setTabs((prev) => [...prev, { key, title, cwd: targetCwd, ptyId: null }]);
    setActiveKey(key);
  };

  useEffect(() => {
    if (terminalRequest && terminalRequest.seq !== lastHandledReqRef.current) {
      lastHandledReqRef.current = terminalRequest.seq;
      addTab(terminalRequest.cwd);
    }
  }, [terminalRequest]);

  useEffect(() => {
    if (terminalOpen && tabs.length === 0 && !terminalRequest) {
      addTab();
    }
  }, [terminalOpen]);

  const removeTab = (key: string) => {
    setTabs((prev) => {
      const next = prev.filter((t) => t.key !== key);
      if (activeKey === key) {
        setActiveKey(next[next.length - 1]?.key ?? "");
      }
      if (next.length < 2) {
        setSplitMode(false);
      }
      if (next.length === 0) {
        setTerminalOpen(false);
      }
      return next;
    });
  };

  const handleToggleSplit = () => {
    if (!splitMode) {
      if (tabs.length < 2) {
        addTab();
      }
      setSplitMode(true);
    } else {
      setSplitMode(false);
    }
  };

  if (!terminalOpen) return null;

  const isRight = terminalDock === "right";
  const isVerticalTabs = terminalTabsLayout === "vertical";
  const effectiveTabListWidth = isRight
    ? Math.min(tabListWidth, Math.max(120, Math.floor(size * 0.36)))
    : tabListWidth;

  const startResizeTabList = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = effectiveTabListWidth;
    const onMove = (ev: MouseEvent) => {
      const next = startW - (ev.clientX - startX);
      setTabListWidth(Math.max(140, Math.min(340, next)));
    };
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  return (
    <div
      className="terminal-panel"
      style={
        isRight
          ? {
              width: size,
              height: "100%",
              borderTop: "none",
              borderLeft: "1px solid var(--border)",
            }
          : { height: size }
      }
    >
      <div className="terminal-header">
        <div className="terminal-tabs" style={{ overflowX: "auto", minWidth: 0 }}>
          <span
            style={{
              fontWeight: 600,
              textTransform: "uppercase",
              fontSize: 11,
              marginRight: 4,
              flexShrink: 0,
            }}
          >
            Terminal
          </span>
          {!isVerticalTabs &&
            tabs.map((t) => (
              <div
                key={t.key}
                role="tab"
                tabIndex={0}
                aria-selected={activeKey === t.key}
                title={t.title}
                className={`terminal-tab-btn ${activeKey === t.key ? "active" : ""}`}
                style={{ flexShrink: 0 }}
                onClick={() => setActiveKey(t.key)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    setActiveKey(t.key);
                  }
                }}
                onAuxClick={(e) => {
                  if (e.button === 1) {
                    e.preventDefault();
                    removeTab(t.key);
                  }
                }}
              >
                <TerminalSquare size={12} style={{ flexShrink: 0 }} />
                <span>{t.title}</span>
                <button
                  type="button"
                  className="terminal-tab-close"
                  title={`Đóng ${t.title}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    removeTab(t.key);
                  }}
                >
                  <X size={12} />
                </button>
              </div>
            ))}
        </div>

        <div className="sidebar-actions" style={{ flexShrink: 0 }}>
          <button className="icon-btn" title="Mở thêm Terminal" onClick={() => addTab()}>
            <Plus size={14} />
          </button>
          <button
            className="icon-btn"
            style={splitMode ? { color: "var(--accent)", background: "rgba(255,198,0,0.12)" } : undefined}
            title={splitMode ? "Gộp lại 1 khung Terminal" : "Chia đôi Terminal (Split)"}
            onClick={handleToggleSplit}
          >
            <Columns2 size={13} />
          </button>
          <button
            className="icon-btn"
            title={isVerticalTabs ? "Chuyển tab Terminal sang ngang" : "Chuyển tab Terminal sang dọc (kiểu VS Code)"}
            onClick={toggleTerminalTabsLayout}
          >
            {isVerticalTabs ? <PanelTop size={14} /> : <List size={14} />}
          </button>
          <button
            className="icon-btn"
            title={isRight ? "Chuyển Terminal nằm ngang (dưới)" : "Chuyển Terminal nằm dọc (bên phải)"}
            onClick={toggleTerminalDock}
          >
            {isRight ? <PanelBottom size={14} /> : <PanelRight size={14} />}
          </button>
          {activeKey && (
            <button className="icon-btn" title="Đóng Terminal hiện tại" onClick={() => removeTab(activeKey)}>
              <Trash2 size={13} />
            </button>
          )}
          <button className="icon-btn" title="Ẩn Panel Terminal (Ctrl+`)" onClick={() => setTerminalOpen(false)}>
            <X size={14} />
          </button>
        </div>
      </div>

      <div className="terminal-content-row">
        <div
          className="terminal-body"
          style={{
            display: "flex",
            flexDirection: isRight ? "column" : "row",
            gap: splitMode ? 6 : 0,
            minWidth: 0,
          }}
        >
          {tabs.map((tab, idx) => {
            const isVisible = splitMode ? true : activeKey === tab.key;
            return (
              <div
                key={tab.key}
                style={{
                  display: isVisible ? "flex" : "none",
                  flex: 1,
                  minWidth: 0,
                  minHeight: 0,
                  borderLeft:
                    splitMode && !isRight && idx > 0 ? "1px solid var(--border)" : "none",
                  borderTop:
                    splitMode && isRight && idx > 0 ? "1px solid var(--border)" : "none",
                  paddingLeft: splitMode && !isRight && idx > 0 ? 6 : 0,
                  paddingTop: splitMode && isRight && idx > 0 ? 6 : 0,
                }}
              >
                <SingleTerminal
                  tab={tab}
                  visible={isVisible}
                  isFocused={activeKey === tab.key}
                  cwd={tab.cwd}
                  onFocus={() => setActiveKey(tab.key)}
                  onPtyReady={(k, ptyId) => {
                    setTabs((prev) => prev.map((t) => (t.key === k ? { ...t, ptyId } : t)));
                  }}
                />
              </div>
            );
          })}
        </div>

        {isVerticalTabs && (
          <>
            <div className="terminal-vtab-resize" onMouseDown={startResizeTabList} />
            <div
              className="terminal-tabs-vertical"
              role="tablist"
              aria-orientation="vertical"
              style={{ width: effectiveTabListWidth }}
            >
              {tabs.map((t) => {
                const isActive = activeKey === t.key;
                return (
                  <div
                    key={t.key}
                    role="tab"
                    tabIndex={0}
                    aria-selected={isActive}
                    title={t.title}
                    className={`terminal-vtab ${isActive ? "active" : ""}`}
                    onClick={() => setActiveKey(t.key)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        setActiveKey(t.key);
                      }
                    }}
                    onAuxClick={(e) => {
                      if (e.button === 1) {
                        e.preventDefault();
                        removeTab(t.key);
                      }
                    }}
                  >
                    <TerminalSquare size={13} style={{ flexShrink: 0 }} />
                    <span className="terminal-vtab-title">{t.title}</span>
                    <button
                      type="button"
                      className="terminal-vtab-close"
                      title={`Đóng ${t.title}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        removeTab(t.key);
                      }}
                    >
                      <X size={12} />
                    </button>
                  </div>
                );
              })}
            </div>
          </>
        )}
      </div>
    </div>
  );
}
