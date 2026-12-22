// The Dictation page: how a recording starts, what it listens to, the pill
// that shows it, and Sketch.
import { useEffect, useState } from "react";
import {
  Bluetooth,
  GameController,
  Hand,
  HandTap,
  Keyboard,
  Microphone,
  MicrophoneSlash,
  PencilSimpleLine,
  Question,
  SpeakerHigh,
  SpeakerLow,
  Subtitles,
  TextT,
  Translate,
} from "@phosphor-icons/react";
import { api, type ActivationMode, type DrawKey, type Microphones, type OtherAudio, type SketchSettings } from "../lib/api";
import type { Ctx } from "./App";
import { PILL_STYLES, PillPicker } from "./PillPicker";
import { Group, More, toggle, type Setting } from "./setting";
import { CAPTURE_HINT, ShortcutKeys, shortcutState } from "./ShortcutKeys";
import { selectedEngine, SpeechModelRow } from "./SpeechModel";
import { Button, Heading, Picker, Row, Sheet, Slider, ToggleRow } from "./ui";

const shortcut: Setting = {
  label: "Shortcut",
  words: "hotkey keys start recording push to talk mouse button",
  Row: ({ ctx, label }) => {
    const { capturing } = shortcutState(ctx.state, "dictate");
    const { captureError, capturingRawHotkey, capturingSketchHotkey, hotkeyNote } = ctx.state;
    const failed = capturingRawHotkey || capturingSketchHotkey ? null : captureError;
    return (
      <Row icon={Keyboard} label={label} detail={capturing ? CAPTURE_HINT : undefined} warning={failed ?? hotkeyNote}>
        <ShortcutKeys ctx={ctx} />
      </Row>
    );
  },
};

const ACTIVATION: { value: ActivationMode; label: string }[] = [
  { value: "pushToTalk", label: "Push to talk" },
  { value: "toggle", label: "Toggle" },
  { value: "holdOrLock", label: "Hold or lock" },
];

const activation: Setting = {
  label: "Activation",
  words: ACTIVATION.map((a) => a.label).join(" "),
  Row: ({ ctx, label }) => {
    const mode = ctx.state.settings.voiceDictation.activationMode;
    return (
      <Row icon={HandTap} label={label} detail={mode === "holdOrLock" ? "Hold to talk, or tap twice to keep recording until you press it again." : undefined}>
        <Picker label={label} value={mode} options={ACTIVATION} onChange={(activationMode) => ctx.saveVd({ activationMode })} />
      </Row>
    );
  },
};

/** Connected microphones, read again whenever you come back to Settings. */
function useMicrophones({ inputDevice, avoidBluetoothMic }: { inputDevice: { id: string; name: string } | null; avoidBluetoothMic: boolean }) {
  const [mics, setMics] = useState<Microphones | null>(null);
  const saved = inputDevice?.id;
  useEffect(() => {
    let live = true;
    const load = () => api.getMicrophones(inputDevice, avoidBluetoothMic).then((m) => live && setMics(m)).catch(console.error);
    load();
    window.addEventListener("focus", load);
    return () => {
      live = false;
      window.removeEventListener("focus", load);
    };
  }, [saved, avoidBluetoothMic]);
  return mics;
}

/** Which mic a recording would really use, when that isn't the one picked. */
function micNote(mics: Microphones | null) {
  if (!mics) return {};
  if (!mics.using) return { warning: "No microphone is connected." };
  if (mics.missing) return { warning: `${mics.missing} isn't connected. Using ${mics.using} instead.` };
  if (mics.avoided) return { detail: `Using ${mics.using}, because ${mics.avoided} is a Bluetooth headset.` };
  return {};
}

const microphone: Setting = {
  label: "Microphone",
  words: "mic input device headset system default",
  Row: ({ ctx, label }) => {
    const vd = ctx.state.settings.voiceDictation;
    const mics = useMicrophones(vd);
    const saved = vd.inputDevice;
    const options = [{ value: "", label: "System default" }, ...(mics?.devices ?? []).map((d) => ({ value: d.id, label: d.name }))];
    if (saved && !options.some((o) => o.value === saved.id)) options.push({ value: saved.id, label: saved.name });
    const pick = (id: string) => {
      const found = mics?.devices.find((d) => d.id === id);
      ctx.saveVd({ inputDevice: found ? { id: found.id, name: found.name } : null });
    };
    return (
      <Row icon={Microphone} label={label} {...micNote(mics)}>
        <Picker label={label} value={saved?.id ?? ""} options={options} onChange={pick} />
      </Row>
    );
  },
};

const language: Setting = {
  label: "Language",
  words: "automatic detect english german french spanish multilingual",
  Row: ({ ctx, label }) => {
    const engine = selectedEngine(ctx);
    if (!engine?.showsLanguagePicker) {
      return (
        <Row icon={Translate} label={label}>
          <span>{engine?.englishOnly ? "English only" : "Automatic"}</span>
        </Row>
      );
    }
    const auto = engine.id === "cohereTranscribe" ? `Automatic (${ctx.state.cohereAutoLanguage})` : "Automatic";
    return (
      <Row icon={Translate} label={label} detail={engine.languageNote}>
        <Picker
          label={label}
          value={ctx.state.settings.voiceDictation.language}
          options={[{ value: "auto", label: auto }, ...ctx.state.languages.map(([value, name]) => ({ value, label: name }))]}
          onChange={(language) => ctx.saveVd({ language })}
        />
      </Row>
    );
  },
};

const OTHER_AUDIO: { value: OtherAudio; label: string }[] = [
  { value: "nothing", label: "Do nothing" },
  { value: "lower", label: "Lower volume" },
  { value: "mute", label: "Mute" },
  { value: "pause", label: "Pause media" },
];

const otherAudio: Setting = {
  label: "Other audio while you talk",
  words: `music videos sound apps ${OTHER_AUDIO.map((o) => o.label).join(" ")}`,
  Row: ({ ctx, label }) => (
    <Row icon={SpeakerHigh} label={label}>
      <Picker label={label} value={ctx.state.settings.voiceDictation.otherAudio} options={OTHER_AUDIO} onChange={(otherAudio) => ctx.saveVd({ otherAudio })} />
    </Row>
  ),
};

const volume: Setting = {
  label: "Lower other apps to",
  words: "volume music quieter percent",
  depends: { on: (ctx) => ctx.state.settings.voiceDictation.otherAudio === "lower", within: otherAudio },
  Row: ({ ctx, label }) => (
    <Row icon={SpeakerLow} label={label}>
      <Slider label={label} min={5} max={80} step={5} value={ctx.state.settings.voiceDictation.lowerToPercent} onCommit={(lowerToPercent) => ctx.saveVd({ lowerToPercent })} />
    </Row>
  ),
};

const muteKey = toggle("muteKey", MicrophoneSlash, "Mute me in calls while dictating", {
  detail: "Holds F13, a key no keyboard has. In Discord, set a Push to Mute keybind to F13.",
  words: "discord f13 friends push to mute sketch",
});

const pill: Setting = {
  label: "Recording pill",
  words: `overlay appearance meter look ${PILL_STYLES.map((s) => s.label).join(" ")}`,
  card: true,
  Row: PillPicker,
};

const saveSketch = (ctx: Ctx, patch: Partial<SketchSettings>) =>
  ctx.save({ ...ctx.state.settings, sketch: { ...ctx.state.settings.sketch, ...patch } });

const sketch: Setting = {
  label: "Sketch",
  words: "draw screen screenshots annotate mark up",
  Row: ({ ctx, label }) => (
    <ToggleRow
      icon={PencilSimpleLine}
      label={label}
      detail="Talk while you draw on the screen. Quill pastes the screenshots with your words."
      checked={ctx.state.settings.sketch.enabled}
      onChange={(enabled) => saveSketch(ctx, { enabled })}
    />
  ),
};

const whileSketching = { on: (ctx: Ctx) => ctx.state.settings.sketch.enabled, within: sketch };

const sketchShortcut: Setting = {
  label: "Sketch shortcut",
  words: "hotkey keys draw",
  depends: whileSketching,
  Row: ({ ctx, label }) => {
    const { capturing } = shortcutState(ctx.state, "sketch");
    return (
      <Row
        icon={Keyboard}
        label={label}
        detail={capturing ? "Hold Ctrl, Alt, Shift or Win, then press another key. Esc cancels." : undefined}
        warning={(capturing && ctx.state.captureError) || ctx.state.sketchHotkeyProblem}
      >
        <ShortcutKeys ctx={ctx} slot="sketch" />
      </Row>
    );
  },
};

const DRAW_KEYS: { value: DrawKey; label: string }[] = [
  { value: "shift", label: "Shift" },
  { value: "ctrl", label: "Ctrl" },
  { value: "alt", label: "Alt" },
];

const drawKey: Setting = {
  label: "Draw key",
  words: "sketch hold pen shift ctrl alt",
  depends: whileSketching,
  Row: ({ ctx, label }) => (
    <Row icon={Hand} label={label}>
      <Picker label={label} value={ctx.state.settings.sketch.drawKey} options={DRAW_KEYS} onChange={(drawKey) => saveSketch(ctx, { drawKey })} />
    </Row>
  ),
};

const sketchHelp: Setting = {
  label: "How Sketch works",
  words: "help guide scrawl",
  depends: whileSketching,
  Row: ({ ctx, label }) => {
    const [open, setOpen] = useState(false);
    const keys = <b className="font-medium text-text">{ctx.state.sketchHotkeyDisplay}</b>;
    const draw = <b className="font-medium text-text">{DRAW_KEYS.find((d) => d.value === ctx.state.settings.sketch.drawKey)?.label}</b>;
    return (
      <>
        <Row icon={Question} label={label}>
          <Button onClick={() => setOpen(true)}>View</Button>
        </Row>
        {open && (
          <Sheet title={label} width={520} onClose={() => setOpen(false)} footer={<Button onClick={() => setOpen(false)}>Done</Button>}>
            <ol className="flex list-decimal flex-col gap-2 pl-5 text-text-2">
              <li>Press {keys} in the app you want to paste into. A red glow marks the screen being recorded.</li>
              <li>Hold {draw} and move to draw, or turn on Draw in the bar and drag. Ctrl+Z undoes the last mark, and your clicks still reach your apps.</li>
              <li>Click around and talk as you go. Quill keeps a screenshot for every group of marks, every click, and every screen that changes and settles.</li>
              <li>
                Press {keys} again, or Finish. Quill pastes the screenshots, then a line for each with what you said. In a terminal it pastes their paths
                instead, which Claude Code turns into images. Esc twice cancels.
              </li>
            </ol>
            <p className="mt-3 text-[13px] text-text-2">
              Screenshots stay in your Quill folder for a day, so you can open them again from the pasted text. The idea and the way you draw come from
              Scrawl by Kit Langton (MIT).
            </p>
          </Sheet>
        )}
      </>
    );
  },
};

const speechModel: Setting = {
  label: "Speech model",
  words: "engine download remove parakeet s1-mini whisper cohere gpu",
  changed: (ctx) => ctx.state.settings.voiceDictation.engine !== ctx.state.defaults.engine,
  Row: SpeechModelRow,
};

const rawShortcut: Setting = {
  label: "Shortcut without cleanup",
  words: "hotkey second keys raw verbatim as spoken",
  changed: (ctx) => ctx.state.settings.voiceDictation.rawHotkey !== null,
  Row: ({ ctx, label }) => {
    const { capturing } = shortcutState(ctx.state, "raw");
    return (
      <Row
        icon={TextT}
        label={label}
        detail={capturing ? CAPTURE_HINT : undefined}
        warning={(capturing && ctx.state.captureError) || ctx.state.rawHotkeyProblem || ctx.state.rawHotkeyNote}
      >
        <ShortcutKeys ctx={ctx} slot="raw" />
      </Row>
    );
  },
};

const livePreview = toggle("livePreview", Subtitles, "Live preview", { detail: "Shows your words in the pill as you speak. Uses more CPU.", words: "overlay" });
const avoidBluetooth = toggle("avoidBluetoothMic", Bluetooth, "Avoid Bluetooth headset mics", { detail: "Headsets sound worse while their mic is on.", words: "microphone" });
const gpuFirst = toggle("gpuFirst", GameController, "Go ahead of games on the GPU", { detail: "Cleans up faster while you play. Can freeze a recording or stream.", words: "graphics card priority speed gaming obs minecraft lag" });

const start = [shortcut, activation, microphone, language, otherAudio, volume, muteKey];
const sketching = [sketch, sketchShortcut, drawKey, sketchHelp];
const more = [speechModel, rawShortcut, livePreview, gpuFirst, avoidBluetooth];
export const DICTATION = [...start, pill, ...sketching, ...more];

export function Dictation({ ctx }: { ctx: Ctx }) {
  return (
    <>
      <Group ctx={ctx} of={start} />
      <Heading>{pill.label}</Heading>
      <PillPicker ctx={ctx} />
      <Group ctx={ctx} of={sketching} />
      <More ctx={ctx} page="dictation" summary="Speech model, second shortcut, live preview, games, Bluetooth" of={more} />
    </>
  );
}
