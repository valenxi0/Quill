// The Sketch controls, floating above the dictation pill: time, Draw, a
// hint, Undo, Cancel and Finish. Clicks here never move focus. Drag anywhere
// but a button to move it; it fades back while the pointer is elsewhere.
import { useEffect, useState, type MouseEvent } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ArrowUUpLeft, PencilSimple } from "@phosphor-icons/react";
import { api, on, type SketchView } from "../lib/api";

function startDrag(e: MouseEvent) {
  if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
  if ("__TAURI_INTERNALS__" in window) getCurrentWindow().startDragging().catch(() => {});
}

function clock(ms: number) {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export default function Bar() {
  const [view, setView] = useState<SketchView | null>(null);
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    // The hidden window still counts as visible, so nothing may keep moving in it.
    let initial = true;
    function update(next: SketchView | null) {
      initial = false;
      setView(next);
    }
    const subs = [on("sketch-view", update), on("sketch-end", () => update(null))];
    api.sketchState().then((v) => {
      if (initial && v) update(v);
    });
    return () => {
      initial = false;
      subs.forEach((p) => p.then((f) => f()));
    };
  }, []);

  const running = view != null;
  useEffect(() => {
    if (!running) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(timer);
  }, [running]);

  if (!view) return null;
  const marks = view.marks === 0 ? "" : ` · ${view.marks} mark${view.marks === 1 ? "" : "s"}`;
  const hint = view.frameLimit ? `Limit of ${view.frameLimit} screens reached. Finish to continue.` : view.penOn ? "Drag to draw" : `Hold ${view.drawKey} and move to draw${marks}`;

  return (
    <div className="flex h-screen items-center p-[2px] opacity-55 transition-opacity duration-300 hover:opacity-100 hover:duration-150">
      <div
        onMouseDown={startDrag}
        className="flex h-full w-full cursor-grab items-center gap-2.5 rounded-full pr-[11px] pl-[17px] text-white select-none active:cursor-grabbing"
        style={{
          background: "rgb(23 23 26 / 0.96)",
          boxShadow: "inset 0 0 0 1px rgb(255 255 255 / 0.1)",
          animation: "rise-in 0.16s ease-out",
        }}
      >
        <span className="flex items-center gap-[7px]">
          <span className="h-[9px] w-[9px] rounded-full bg-[#ff3b30]" style={{ animation: "sketch-breathe 0.9s ease-in-out infinite alternate-reverse" }} />
          <span className="w-[34px] text-[14px] font-semibold tabular-nums">{clock(now - view.startedAt)}</span>
        </span>
        <span className="h-[22px] w-px bg-white/15" />
        <button
          onClick={() => api.sketchAction("pen")}
          title={view.penOn ? "Drag to draw. Click to go back to using the screen." : "Turn on to draw by dragging"}
          className="flex h-[30px] items-center gap-1.5 rounded-full px-2.5 text-[13px] font-semibold transition-colors"
          style={{ background: view.penOn ? "#ff3b30" : "rgb(255 255 255 / 0.1)" }}
        >
          <PencilSimple size={14} weight="bold" />
          Draw
        </button>
        <span title={hint} className={view.frameLimit ? "min-w-0 flex-1 text-[12px] leading-tight text-amber-200" : "min-w-0 flex-1 truncate text-[12px] text-white/60"}>{hint}</span>
        <button
          onClick={() => api.sketchAction("undo")}
          disabled={view.marks === 0}
          title="Undo the last mark (Ctrl+Z)"
          className="flex h-[30px] w-[30px] items-center justify-center rounded-full bg-white/10 transition-opacity disabled:opacity-40"
        >
          <ArrowUUpLeft size={14} weight="bold" />
        </button>
        <button onClick={() => api.sketchAction("cancel")} className="px-1 text-[13px] font-medium text-white/75 hover:text-white">
          Cancel
        </button>
        <button
          onClick={() => api.sketchAction("finish")}
          title={view.finishShortcut ? `Finish (${view.finishShortcut})` : "Finish"}
          className="flex h-[30px] items-center rounded-full bg-[#0a84ff] px-3.5 text-[13px] font-semibold hover:brightness-110"
        >
          Finish
        </button>
      </div>
    </div>
  );
}
