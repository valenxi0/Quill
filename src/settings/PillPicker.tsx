import { useEffect, useState } from "react";
import { Check } from "@phosphor-icons/react";
import type { PillStyle } from "../lib/api";
import { DotScope } from "../overlay/dotScope/DotScope";
import { demoLoudness } from "../overlay/dotScope/scope";
import { METER_HISTORY, METERS, type MeterStyle } from "../overlay/meters";
import { useDocumentVisible } from "../overlay/ticker";
import type { Ctx } from "./App";
import { isStill } from "./dither";
import { Card, cx, radioKeys } from "./ui";

export const PILL_STYLES: { value: PillStyle; label: string }[] = [
  { value: "bars", label: "Bars" },
  { value: "waveform", label: "Waveform" },
  { value: "dots", label: "Dots" },
  { value: "glow", label: "Glow" },
];

/** A fake voice for the previews: syllable bursts with pauses between phrases. */
function fakeLevel(seconds: number): number {
  const phrase = Math.sin(seconds * 0.9) + Math.sin(seconds * 0.37 + 1) > -0.6 ? 1 : 0.05;
  const syllable = Math.max(0, Math.sin(seconds * 9.5) * 0.55 + Math.sin(seconds * 5.3 + 2) * 0.35 + 0.25);
  return Math.min(1, Math.max(0, phrase * syllable * 0.85));
}

/** Same cadence as the microphone readings while recording. */
const TICK_MS = 83;

function fakeHistory(seconds: number) {
  return Array.from({ length: METER_HISTORY }, (_, i) => fakeLevel(seconds - (METER_HISTORY - 1 - i) * (TICK_MS / 1000)));
}

/** Fake readings for the previews. They only tick while Settings is visible. */
function useFakeLevels(running: boolean) {
  const [levels, setLevels] = useState(() => fakeHistory(4));
  useEffect(() => {
    if (!running) return;
    const start = performance.now();
    const id = setInterval(() => {
      const seconds = 4 + (performance.now() - start) / 1000;
      setLevels((prev) => [...prev.slice(1), fakeLevel(seconds)]);
    }, TICK_MS);
    return () => clearInterval(id);
  }, [running]);
  return levels;
}

/** As wide as the other pills. */
const DOTS_PREVIEW_WIDTH = 88;

const pickerStart = performance.now();

/** Hex Lab's synthetic voice, for the Dots preview. */
function demoVoice() {
  return demoLoudness((performance.now() - pickerStart) / 1000);
}

function MiniPill({ children }: { children: React.ReactNode }) {
  return <span className="flex h-9 items-center rounded-full border-[1.25px] border-danger bg-[#0a0a0a] px-[13px]">{children}</span>;
}

function Meter({ style, levels, reduced }: { style: MeterStyle; levels: number[]; reduced: boolean }) {
  const Draw = METERS[style];
  return <Draw levels={levels} reduced={reduced} />;
}

export function PillPicker({ ctx }: { ctx: Ctx }) {
  const value = ctx.state.settings.voiceDictation.pillStyle;
  const visible = useDocumentVisible();
  const reduced = isStill();
  const levels = useFakeLevels(visible && !reduced);
  const pick = (next: PillStyle) => {
    if (next !== value) ctx.saveVd({ pillStyle: next });
  };
  return (
    <Card role="radiogroup" aria-label="Recording pill">
      <div className="grid grid-cols-4" onKeyDown={radioKeys(PILL_STYLES.map((s) => s.value), value, pick)}>
        {PILL_STYLES.map((s) => {
          const selected = s.value === value;
          return (
            <button
              key={s.value}
              type="button"
              data-row
              role="radio"
              aria-checked={selected}
              tabIndex={selected ? 0 : -1}
              onClick={() => pick(s.value)}
              className={cx(
                "relative isolate grid justify-items-center gap-[9px] overflow-hidden border-hairline pt-4 pb-3 font-medium outline-offset-[-2px] transition-[background-color] duration-[120ms] data-lit:bg-lit [&+&]:border-l",
                !selected && "text-text-2",
              )}
            >
              <span aria-hidden="true" className="flex h-10 items-center">
                {s.value === "dots" ? (
                  <DotScope stage="recording" loudness={demoVoice} reduced={reduced} width={DOTS_PREVIEW_WIDTH} />
                ) : (
                  <MiniPill>
                    <Meter style={s.value} levels={levels} reduced={reduced} />
                  </MiniPill>
                )}
              </span>
              <span className="flex items-center gap-[5px]">
                {selected && <Check size={14} className="text-glow" />}
                {s.label}
              </span>
            </button>
          );
        })}
      </div>
    </Card>
  );
}
