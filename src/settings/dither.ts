// Quill's dither: an ordered (8x8 Bayer) pattern of blue pixels, drawn on small
// 2D canvases. It rises from the bottom-right corner of the lit row and the
// open page's sidebar item, and fills the charts on Home. The thresholds match
// dithercn's dither-core. That engine draws with WebGL, eight canvases at
// most, and can't thin itself behind a row's text, so this is its own.
import { onTick } from "../overlay/ticker";

const N = 8;
const BAYER = (() => {
  const out = new Float32Array(N * N);
  for (let y = 0; y < N; y++) {
    for (let x = 0; x < N; x++) {
      let rank = 0;
      for (let bit = 1; bit < N; bit *= 2) {
        const bx = Math.floor(x / bit) % 2;
        const by = Math.floor(y / bit) % 2;
        rank = rank * 4 + 2 * ((bx + by) % 2) + by;
      }
      out[y * N + x] = (rank + 0.5) / (N * N);
    }
  }
  return out;
})();

const inked = (tone: number, x: number, y: number) => tone > BAYER[(y % N) * N + (x % N)]!;

/** One dither cell in CSS pixels: about 2, and always whole screen pixels. */
const cellSize = () => Math.max(1, Math.round(2 * devicePixelRatio)) / devicePixelRatio;

/** Whether Windows' "Animation effects" is off. */
export const isStill = () =>
  document.documentElement.classList.contains("reduced-motion") || matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Faint to bright, as the tone rises. */
const INKS = [
  [31, 40, 75],
  [41, 58, 120],
  [58, 92, 200],
  [96, 132, 255],
] as const;
const inkFor = (tone: number) => INKS[tone < 0.2 ? 0 : tone < 0.4 ? 1 : tone < 0.68 ? 2 : 3];

/** Left, right, top and bottom, in cells. */
type Box = [number, number, number, number];

interface Swell {
  canvas: HTMLCanvasElement;
  /** Where text and controls sit; the dither thins out there. */
  keepClear: Box[];
  /** How far left it may reach, and does in this row, in cells. */
  maxReach: number;
  reach: number;
  drifts: boolean;
  /** 0 is gone, 1 is fully risen. */
  risen: number;
  target: 0 | 1;
  forget: () => void;
}

const swells = new Map<HTMLElement, Swell>();
let stop: (() => void) | undefined;
let last = 0;

const RISE_MS = 240;
const FALL_MS = 160;
const NAV_REACH = 62;
const ROW_REACH = 135;
const MAX_WIDTH = 300;

function measure(el: HTMLElement, s: Swell) {
  const cell = cellSize();
  const { canvas } = s;
  canvas.width = Math.ceil(Math.min(MAX_WIDTH, el.clientWidth) / cell);
  canvas.height = Math.ceil(el.clientHeight / cell);
  canvas.style.width = `${canvas.width * cell}px`;
  canvas.style.height = `${canvas.height * cell}px`;
  s.reach = Math.min(s.maxReach, canvas.width * 0.95);

  const origin = canvas.getBoundingClientRect();
  const boxes: DOMRect[] = [...el.querySelectorAll("select, svg, input")].map((e) => e.getBoundingClientRect());
  const texts = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  while (texts.nextNode()) {
    const node = texts.currentNode;
    if (!node.textContent?.trim() || node.parentElement?.closest("select")) continue;
    range.selectNodeContents(node);
    const text = range.getBoundingClientRect();
    // Cut-off text ends where its box does.
    const right = Math.min(text.right, node.parentElement!.getBoundingClientRect().right);
    boxes.push(new DOMRect(text.left, text.top, right - text.left, text.height));
  }
  s.keepClear = boxes
    .filter((b) => b.width > 0 && b.right > origin.left)
    .map((b) => [
      (b.left - origin.left) / cell,
      (b.right - origin.left) / cell,
      (b.top - origin.top) / cell + 2,
      (b.bottom - origin.top) / cell - 2,
    ]);
}

function paint({ canvas, keepClear, reach, risen }: Swell, t: number) {
  const { width, height } = canvas;
  const g = canvas.getContext("2d");
  if (!g || !width || !height) return;
  const strength = 1 - (1 - risen) ** 3;
  const image = g.createImageData(width, height);
  const across = reach * (0.35 + 0.65 * strength);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const u = (width - x) / across;
      const v = (height - y) / (height * 1.05);
      const drift = Math.sin(x * 0.085 + t * 0.7) * 0.05 + Math.sin(x * 0.031 - t * 0.45 + y * 0.2) * 0.05;
      let tone = Math.max(0, 1 - Math.hypot(u, v) + drift * (1 - u)) * 0.8 * strength;
      if (tone === 0) continue;
      for (const [left, right, top, bottom] of keepClear) {
        const away = Math.max(left - x, x - right, (top - y) * 1.6, (y - bottom) * 1.6, 0);
        if (away < 9) tone *= 0.22 + (0.78 * away) / 9;
      }
      // The pattern is pinned to the right edge, so it holds still as the window resizes.
      if (inked(tone, x + N * 100 - width, y)) image.data.set([...inkFor(tone), 255], (y * width + x) * 4);
    }
  }
  g.putImageData(image, 0, 0);
}

function step() {
  const now = performance.now();
  const elapsed = Math.min(100, now - last);
  last = now;
  if (document.hidden) return;
  let busy = false;
  for (const [el, s] of swells) {
    if (!el.isConnected) {
      drop(el, s);
      continue;
    }
    const before = s.risen;
    s.risen = s.target ? Math.min(1, before + elapsed / RISE_MS) : Math.max(0, before - elapsed / FALL_MS);
    if (!s.target && s.risen === 0) {
      drop(el, s);
      continue;
    }
    const drifting = s.drifts && s.target === 1;
    if (drifting || s.risen !== before) {
      paint(s, s.drifts ? now / 1000 : 1);
      busy = true;
    }
  }
  if (!busy) {
    stop?.();
    stop = undefined;
  }
}

function run() {
  if (stop) return;
  last = performance.now();
  stop = onTick(step);
}

function drop(el: HTMLElement, s: Swell) {
  s.forget();
  s.canvas.remove();
  swells.delete(el);
}

/**
 * Raise or lower the dither behind `el`, which needs `position: relative`,
 * `isolation: isolate` and hidden overflow. A drifting one keeps moving slowly
 * while it is up. `now` skips the fade, for keyboard focus.
 */
export function setSwell(el: HTMLElement, up: boolean, { drifts = true, now = false } = {}) {
  let s = swells.get(el);
  if (!s) {
    if (!up) return;
    const canvas = document.createElement("canvas");
    canvas.className = "dither";
    canvas.setAttribute("aria-hidden", "true");
    el.append(canvas);
    const made: Swell = {
      canvas,
      keepClear: [],
      maxReach: drifts ? ROW_REACH : NAV_REACH,
      reach: 0,
      drifts: drifts && !isStill(),
      risen: 0,
      target: 1,
      forget: () => {
        resize.disconnect();
        content.disconnect();
      },
    };
    const again = () => {
      measure(el, made);
      paint(made, 1);
    };
    const resize = new ResizeObserver(again);
    const content = new MutationObserver(again);
    s = made;
    swells.set(el, s);
    measure(el, s);
    resize.observe(el);
    content.observe(el, { childList: true, characterData: true, subtree: true });
  }
  s.target = up ? 1 : 0;
  if (now || isStill()) {
    s.risen = s.target;
    paint(s, 1);
  }
  run();
}

const BRIGHT = "#6084ff";
const DEEP = "#3a5cc8";
const TODAY = "#dfe6ff";
const TRACK = "#4a4a50";

function sized(canvas: HTMLCanvasElement, width: number, height: number) {
  const cell = cellSize();
  canvas.width = Math.floor(width / cell);
  canvas.height = Math.floor(height / cell);
  canvas.style.imageRendering = "pixelated";
  return canvas.getContext("2d");
}

/** A day's column, `share` (0 to 1) of the way up: dense on top, thinning down. */
export function paintColumn(canvas: HTMLCanvasElement, share: number, today: boolean) {
  const g = sized(canvas, canvas.clientWidth, canvas.clientHeight);
  if (!g) return;
  const { width, height } = canvas;
  const tall = Math.max(2, Math.round(share * height));
  const top = height - tall;
  for (let y = top; y < height; y++) {
    const down = (y - top) / tall;
    g.fillStyle = today ? TODAY : down < 0.45 ? BRIGHT : DEEP;
    for (let x = 0; x < width; x++) if (y === top || inked(1 - down * 0.92, x, y)) g.fillRect(x, y, 1, 1);
  }
}

/** A share of the widest app (0 to 1), over a faint track. */
export function paintShare(canvas: HTMLCanvasElement, share: number) {
  const g = sized(canvas, canvas.clientWidth, canvas.clientHeight);
  if (!g) return;
  const { width, height } = canvas;
  const filled = share * width;
  for (let x = 0; x < width; x++) {
    const along = x / filled;
    g.fillStyle = along >= 1 ? TRACK : along > 0.55 ? BRIGHT : DEEP;
    for (let y = 0; y < height; y++) if (inked(along < 1 ? 0.2 + 0.8 * along : 0.07, x, y)) g.fillRect(x, y, 1, 1);
  }
}

const RACE_AFTER_MS = 650;
const RACE_MS = 1400;

/** Waits as bars that fill at their true relative speed, the last one in blue. */
export function raceBars(canvases: HTMLCanvasElement[], waits: number[]) {
  const longest = Math.max(...waits);
  const draw = (elapsed: number) =>
    canvases.forEach((canvas, i) => {
      const g = sized(canvas, canvas.clientWidth, canvas.clientHeight);
      if (!g) return;
      const share = waits[i]! / longest;
      const full = Math.round(canvas.width * share);
      const filled = full * Math.min(1, Math.max(0, elapsed) / (RACE_MS * share));
      const blue = i === canvases.length - 1;
      for (let x = 0; x < filled; x++) {
        const along = x / full;
        g.fillStyle = !blue ? "#5a5d6b" : along > 0.55 ? BRIGHT : DEEP;
        const tone = blue ? 0.35 + 0.65 * along : 0.3 + 0.3 * along;
        for (let y = 0; y < canvas.height; y++) if (inked(tone, x, y)) g.fillRect(x, y, 1, 1);
      }
    });
  if (isStill()) {
    draw(RACE_MS);
    return () => {};
  }
  const start = performance.now() + RACE_AFTER_MS;
  const stopRace = onTick(() => {
    const elapsed = performance.now() - start;
    draw(elapsed);
    if (elapsed >= RACE_MS) stopRace();
  });
  return stopRace;
}

/** The app icon: a rounded tile with five bars cut out, as [center, half height]. */
const TILE = { half: 23.5, corner: 11 };
const BARS = [[-14, 5], [-7, 10], [0, 15], [7, 10], [14, 5]] as const;
const BAR_WIDTH = 4;
/** Drawn this much larger, in cells, so only its top left fits. */
const LOGO_SCALE = 1.75;
const LOGO_RISE_MS = 900;

/** Below 0 inside a box with round corners, else how far away it is. */
const fromBox = (x: number, y: number, halfWidth: number, halfHeight: number, corner: number) => {
  const dx = Math.abs(x) - halfWidth + corner;
  const dy = Math.abs(y) - halfHeight + corner;
  return Math.hypot(Math.max(dx, 0), Math.max(dy, 0)) + Math.min(Math.max(dx, dy), 0) - corner;
};

/** How much taller or shorter bar `i` is now, as if someone were speaking slowly. */
const voice = (t: number, i: number) => Math.sin(t * 2.1 - i * 0.9) * 0.16 + Math.sin(t * 3.3 + i * 1.7) * 0.1;

function paintLogo(canvas: HTMLCanvasElement, t: number, risen: number) {
  const { width, height } = canvas;
  const g = canvas.getContext("2d");
  if (!g || !width || !height) return;
  const strength = 1 - (1 - risen) ** 3;
  const image = g.createImageData(width, height);
  const centerX = width - 11;
  const centerY = height / 2 + 22;
  const breath = Math.sin(t * 0.9);
  const bars = BARS.map(([center, half], i) => [center, half + voice(t, i) * half] as const);
  for (let py = 0; py < height; py++) {
    for (let px = 0; px < width; px++) {
      const x = px - centerX + 0.5;
      const y = py - centerY + 0.5;
      const [u, v] = [x / LOGO_SCALE, y / LOGO_SCALE];
      if (bars.some(([center, half]) => fromBox(u - center, v, BAR_WIDTH / 2, half, 2) <= 0)) continue;
      const edge = fromBox(u, v, TILE.half, TILE.half, TILE.corner) * LOGO_SCALE;
      const drift = Math.sin(x * 0.085 + t * 0.7) * 0.05 + Math.sin(x * 0.031 - t * 0.45 + y * 0.2) * 0.05;
      const tone =
        edge <= 0
          ? // Fuller toward the bottom right.
            0.7 + (x + y) * 0.003 + drift * 1.5 + breath * 0.09
          : // The glow around the tile swells and sinks.
            0.26 * Math.max(0, 1 - edge / (17 + breath * 5)) ** 1.6 + (edge < 14 ? drift * 0.5 : 0);
      if (inked(tone * strength, px, py)) image.data.set([...inkFor(edge <= 0 ? tone + 0.12 : tone), 255], (py * width + px) * 4);
    }
  }
  g.putImageData(image, 0, 0);
}

/** The app icon in dither, breathing until the returned function is called. */
export function breatheLogo(canvas: HTMLCanvasElement) {
  const cell = cellSize();
  canvas.width = Math.floor(canvas.clientWidth / cell);
  canvas.height = Math.floor(canvas.clientHeight / cell);
  canvas.style.imageRendering = "pixelated";
  if (isStill()) {
    paintLogo(canvas, 1, 1);
    return () => {};
  }
  const start = performance.now();
  return onTick(() => {
    const elapsed = performance.now() - start;
    if (!document.hidden) paintLogo(canvas, elapsed / 1000, Math.min(1, elapsed / LOGO_RISE_MS));
  });
}
