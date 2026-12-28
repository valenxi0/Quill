// The ink layer: a soft red glow along the edges of the monitor being
// recorded, the stroke being drawn, and finished marks that fade a moment
// after they are drawn. Points arrive from Rust in this window's CSS pixels.
import { useEffect, useRef, useState } from "react";
import { api, on, type Point } from "../lib/api";

interface Mark {
  id: number;
  path: string;
  at: Point;
  label: string;
}

/** How long a finished mark stays before it fades, and how long the fade takes. */
const HOLD_MS = 1400;
const FADE_MS = 500;
const INK = "rgb(255 59 48)";

/** Quadratic curves through the midpoints, like the screenshots get. */
function smoothPath(points: Point[]): string {
  if (points.length < 2) return "";
  const at = (i: number) => points[i]!;
  let d = `M${at(0)[0]} ${at(0)[1]}`;
  if (points.length === 2) return `${d}L${at(1)[0]} ${at(1)[1]}`;
  for (let i = 1; i < points.length; i++) {
    const [px, py] = at(i - 1);
    const [x, y] = at(i);
    d += `Q${px} ${py} ${(px + x) / 2} ${(py + y) / 2}`;
  }
  const [lx, ly] = at(points.length - 1);
  return `${d}L${lx} ${ly}`;
}

export default function Ink() {
  const [active, setActive] = useState(false);
  const [pen, setPen] = useState(false);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [marks, setMarks] = useState<Mark[]>([]);
  const nextId = useRef(1);

  useEffect(() => {
    const surface = canvas.current!;
    const ctx = surface.getContext("2d")!;
    // Undefined until the first state query or a newer lifecycle event wins.
    let live: boolean | undefined;
    let frame = 0;
    let tailX = 0, tailY = 0;
    let last: Point | undefined;
    const pending: Point[] = [];
    function clear() {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
      pending.length = 0;
      if (last) ctx.clearRect(0, 0, surface.width, surface.height);
      last = undefined;
    }
    function paint() {
      frame = 0;
      const scale = window.devicePixelRatio;
      const width = Math.round(window.innerWidth * scale);
      const height = Math.round(window.innerHeight * scale);
      if (surface.width !== width || surface.height !== height) {
        surface.width = width;
        surface.height = height;
        last = undefined;
      }
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      ctx.lineWidth = 4;
      ctx.lineCap = ctx.lineJoin = "round";
      ctx.strokeStyle = INK;
      ctx.beginPath();
      if (last) ctx.moveTo(tailX, tailY);
      for (const [x, y] of pending) {
        if (last) {
          tailX = (last[0] + x) / 2;
          tailY = (last[1] + y) / 2;
          ctx.quadraticCurveTo(last[0], last[1], tailX, tailY);
        } else {
          tailX = x;
          tailY = y;
          ctx.moveTo(x, y);
        }
        last = [x, y];
      }
      ctx.stroke();
      pending.length = 0;
    }
    const subs = [
      on("sketch-start", () => {
        live = true;
        setMarks([]);
        clear();
        setPen(false);
        setActive(true);
      }),
      on("sketch-end", () => {
        live = false;
        setActive(false);
        setPen(false);
        clear();
        // A hidden 4K canvas would otherwise retain its backing store.
        surface.width = surface.height = 0;
      }),
      on("sketch-live", (points) => {
        if (!live) return;
        if (!points.length) return clear();
        for (const point of points) pending.push(point);
        if (!frame) frame = requestAnimationFrame(paint);
      }),
      on("sketch-pen", setPen),
      on("sketch-commit", ({ points, label }) => {
        if (!live) return;
        const id = nextId.current++;
        setMarks((m) => [...m, { id, path: smoothPath(points), at: points[0] ?? [0, 0], label }]);
        setTimeout(() => setMarks((m) => m.filter((x) => x.id !== id)), HOLD_MS + FADE_MS);
      }),
      on("sketch-undo", () => setMarks((m) => m.slice(0, -1))),
    ];
    // Opened mid-Sketch (the first one): show at once.
    api.sketchState().then((v) => {
      if (live !== undefined || !v) return;
      live = true;
      setPen(v.penOn);
      setActive(true);
    });
    return () => {
      live = false;
      clear();
      subs.forEach((p) => p.then((f) => f()));
    };
  }, []);

  return (
    <div
      className="fixed inset-0"
      style={{
        cursor: pen ? "crosshair" : "default",
        opacity: active ? 1 : 0,
        transition: active ? "opacity 700ms ease-out" : "opacity 350ms ease-in",
      }}
    >
      <Glow strong={pen} moving={active} />
      <svg className="absolute inset-0 h-full w-full" fill="none" stroke={INK} strokeWidth={4} strokeLinecap="round" strokeLinejoin="round">
        {marks.map((m) => (
          <g key={m.id} style={{ animation: `sketch-mark-fade ${FADE_MS}ms ease-in ${HOLD_MS}ms forwards` }}>
            <path d={m.path} />
          </g>
        ))}
      </svg>
      <canvas ref={canvas} className="absolute inset-0 h-full w-full" />
      {marks.map((m) => (
        <Tag key={m.id} at={m.at} text={m.label} />
      ))}
    </div>
  );
}

/** A soft red light fading in from every edge. Stronger while Draw is on,
 * since clicks no longer reach the apps. Still between Sketches: the hidden
 * window would go on drawing it. */
function Glow({ strong, moving }: { strong: boolean; moving: boolean }) {
  const depth = strong ? 64 : 44;
  const edge = strong ? 0.42 : 0.26;
  const middle = strong ? 0.12 : 0.07;
  const stops = (dir: string) =>
    `linear-gradient(${dir}, rgb(255 59 48 / ${edge}) 0%, rgb(255 59 48 / ${middle}) 35%, rgb(255 59 48 / 0) 100%)`;
  const base = "absolute transition-[width,height] duration-200";
  return (
    <div className="absolute inset-0" style={{ animation: "sketch-breathe 1.8s ease-in-out infinite alternate", animationPlayState: moving ? "running" : "paused" }}>
      <div className={`${base} inset-x-0 top-0`} style={{ height: depth, background: stops("to bottom") }} />
      <div className={`${base} inset-x-0 bottom-0`} style={{ height: depth, background: stops("to top") }} />
      <div className={`${base} inset-y-0 left-0`} style={{ width: depth, background: stops("to right") }} />
      <div className={`${base} inset-y-0 right-0`} style={{ width: depth, background: stops("to left") }} />
    </div>
  );
}

/** The mark's time, up and to the left of where it began. */
function Tag({ at, text }: { at: Point; text: string }) {
  return (
    <span
      className="absolute rounded-full px-2 py-0.5 text-[12px] font-bold tabular-nums text-white"
      style={{
        left: Math.max(4, at[0] - 52),
        top: Math.max(4, at[1] - 30),
        background: "rgb(20 20 23 / 0.9)",
        animation: `sketch-mark-fade ${FADE_MS}ms ease-in ${HOLD_MS}ms forwards`,
      }}
    >
      {text}
    </span>
  );
}
