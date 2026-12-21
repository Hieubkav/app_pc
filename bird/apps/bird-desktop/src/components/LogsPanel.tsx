import { useState } from "react";
import { AlertTriangle, Terminal, Trash2 } from "lucide-react";
import { formatTime } from "../lib/api";
import type { LogEntry, RuntimeSnapshot } from "../lib/types";

interface Props {
  snapshot: RuntimeSnapshot;
  logs: LogEntry[];
  onClearLogs: () => void;
}

const LEVEL_CLS: Record<string, string> = {
  info: "bg-sky-100 text-sky-900",
  warn: "bg-amber-100 text-amber-900",
  error: "bg-rose-100 text-rose-900",
  debug: "bg-slate-100 text-slate-600",
};

export function LogsPanel({ snapshot, logs, onClearLogs }: Props) {
  const [sourceFilter, setSourceFilter] = useState("all");
  const sources = ["all", ...Array.from(new Set(logs.map((l) => l.source)))];
  const filtered =
    sourceFilter === "all" ? logs : logs.filter((l) => l.source === sourceFilter);

  return (
    <div className="space-y-5">
      {snapshot.port_conflicts.length > 0 && (
        <div className="bird-card rounded-xl border-l-4 border-amber-500 bg-amber-50/90 p-4">
          <div className="flex items-center gap-2 text-xs font-bold text-amber-950">
            <AlertTriangle className="h-4 w-4 text-amber-600" />
            Phát hiện tiến trình đang giữ cổng hệ thống (Herd / XAMPP / dịch vụ khác)
          </div>
          <div className="mt-2.5 flex flex-wrap gap-2">
            {snapshot.port_conflicts.map((c) => (
              <span
                key={`${c.port}-${c.pid}`}
                className="rounded-lg bg-white px-3 py-1 font-mono text-xs font-semibold text-amber-900 shadow-2xs"
              >
                Port :{c.port} → {c.process_name} {c.pid ? `(PID ${c.pid})` : ""}
              </span>
            ))}
          </div>
        </div>
      )}

      <div className="bird-card rounded-xl p-5">
        <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <Terminal className="h-4 w-4 text-sky-600" />
            <h2 className="text-sm font-bold text-slate-900">Nhật ký Engine Realtime</h2>
            <div className="ml-2 flex flex-wrap gap-1.5">
              {sources.map((src) => (
                <button
                  key={src}
                  type="button"
                  onClick={() => setSourceFilter(src)}
                  className={`rounded-full px-2.5 py-0.5 text-xs font-semibold transition ${
                    sourceFilter === src
                      ? "bg-sky-600 text-white"
                      : "bg-slate-100 text-slate-600 hover:bg-slate-200 hover:text-slate-900"
                  }`}
                >
                  {src}
                </button>
              ))}
            </div>
          </div>

          <button
            type="button"
            onClick={onClearLogs}
            className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 px-3 py-1.5 text-xs font-semibold text-slate-600 transition hover:bg-slate-200 hover:text-slate-900"
          >
            <Trash2 className="h-3.5 w-3.5" /> Xóa log
          </button>
        </div>

        <div className="h-[520px] overflow-auto rounded-xl bg-slate-50 p-4 font-mono text-xs">
          {filtered.length === 0 ? (
            <div className="py-12 text-center text-slate-500">Chưa có log nào.</div>
          ) : (
            <div className="space-y-2">
              {[...filtered].reverse().map((l) => (
                <div
                  key={l.id}
                  className="flex items-start gap-2.5 rounded-lg bg-white px-3 py-2 leading-relaxed shadow-2xs"
                >
                  <span className="shrink-0 text-slate-400">{formatTime(l.timestamp)}</span>
                  <span
                    className={`shrink-0 rounded-full px-2 py-0.5 text-[10px] font-bold uppercase ${
                      LEVEL_CLS[l.level] ?? LEVEL_CLS.info
                    }`}
                  >
                    {l.level}
                  </span>
                  <span className="shrink-0 font-semibold text-indigo-700">[{l.source}]</span>
                  <span className="break-all text-slate-800">{l.message}</span>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
