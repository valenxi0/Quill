// Browser-only preview of the UI with a fake backend (`npm run dev`, then open
// http://localhost:1420). Never loaded inside the Tauri app.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import type { InputDevice, Insights, KnownApp, Microphones, PillStyle, SavedDevice, Settings, UiState } from "./api";
import pkg from "../../package.json";

const params = new URLSearchParams(location.search);
const shortcuts = params.has("shortcuts");

// JSON literal checked against Settings::default() by the Rust contract test.
const baseSettings: Settings = {
  "enabled": true,
  "launchAtLogin": true,
  "onboarded": false,
  "seenNews": "",
  "voiceDictation": {
    "engine": "parakeetS1",
    "activationMode": "pushToTalk",
    "hotkey": {
      "vk": 77,
      "modifiers": 3
    },
    "rawHotkey": null,
    "cleanupLevel": "full",
    "formalRegister": false,
    "lowercaseCasual": false,
    "layoutCues": true,
    "language": "auto",
    "writesNumbers": true,
    "adaptsToApp": true,
    "learnsCorrections": true,
    "historyEnabled": false,
    "insightsEnabled": true,
    "vocabulary": [],
    "appStyles": [],
    "fitsToCursor": true,
    "spokenEnter": false,
    "splitsTerminalPastes": true,
    "livePreview": false,
    "inputDevice": null,
    "avoidBluetoothMic": true,
    "otherAudio": "nothing",
    "lowerToPercent": 20,
    "muteKey": false,
    "gpuFirst": false,
    "vocabularyBoost": false,
    "restoreClipboard": false,
    "historyRetention": "day",
    "historyAudio": false,
    "pillStyle": "bars"
  },
  "sketch": {
    "enabled": true,
    "hotkey": {
      "vk": 83,
      "modifiers": 3
    },
    "drawKey": "shift",
    "capture": "automatic",
    "paste": "zooms",
    "retention": "day"
  }
};
const defaults = baseSettings.voiceDictation;

const settings: Settings = {
  ...baseSettings,
  onboarded: params.has("onboarded"),
  seenNews: params.has("news") ? "" : "0.4",
  voiceDictation: {
    ...defaults,
    ...(shortcuts && { activationMode: "holdOrLock", hotkey: { vk: 0xa5, modifiers: 0 }, rawHotkey: { vk: 0x05, modifiers: 0 } }),
    historyEnabled: !params.has("off"),
    // ?recordings previews entries with audio.
    historyAudio: params.has("recordings"),
    insightsEnabled: !params.has("off"),
    vocabulary: [
      { id: "a", phrase: "mac island", replacement: "Nano", kind: "vocabulary", isEnabled: true },
      { id: "b", phrase: "my sign off", replacement: "Best,\nAlex", kind: "snippet", isEnabled: true },
      { id: "c", phrase: "cube cuddle", replacement: "kubectl", kind: "vocabulary", isEnabled: true, appExe: "code.exe" },
    ],
    appStyles: [{ appExe: "discord.exe", level: "light" }],
    inputDevice: params.has("missingmic") ? { id: "{0.0.1.00000000}.{gone}", name: "Yeti Nano" } : null,
    otherAudio: "lower",
    // ?pill=dots previews another pill style.
    pillStyle: (params.get("pill") as PillStyle | null) ?? "bars",
  },
};

const asset = (id: string, title: string, size: number, state: unknown) => ({
  id, title, size, license: "MIT", licenseNote: `${title} license note.`, runtime: "whisper.cpp", state,
});

const state: UiState = {
  settings,
  defaults,
  status: { kind: "ready", title: "Ready · Ctrl+Alt+M", detail: "Hold the shortcut while you speak. Release to finish.", hotkeyProblem: null, engineLoaded: true, engineLoading: false, warmError: null, hotwordsUnavailable: false },
  engines: [
    { id: "parakeetS1", title: "Parakeet + S1-mini", badge: "Best quality · Heaviest", summary: "Best English results. Parakeet recognizes speech; S1-mini by Superwhisper removes fillers and false starts and writes numbers, dates, and emails properly.", languageNote: "Parakeet hears 25 European languages on its own. S1-mini cleanup runs on English; other languages are written as recognized.", recognizer: "parakeet", hasCleanup: true, showsLanguagePicker: false, supported: true, ready: true, busy: false, hasData: true, englishOnly: false, updateAvailable: false,
      assets: [asset("parakeetTdt06bV3", "Parakeet TDT 0.6B v3", 670478772, { state: "downloaded" }), asset("s1Mini", "S1-mini", 484232348, { state: "downloaded" })] },
    { id: "cohereTranscribe", title: "Cohere Transcribe", badge: "Experimental · Slow", summary: "Experimental. Strong on German, French, Spanish…", languageNote: "Cohere cannot detect the language: speech in another one comes out translated. Automatic follows your PC's language.", recognizer: "cohere", hasCleanup: false, showsLanguagePicker: true, supported: true, ready: false, busy: !params.has("idle"), hasData: true, englishOnly: false, updateAvailable: false,
      assets: [asset("cohereTranscribe", "Cohere Transcribe 03-2026", 2888151330, params.has("idle") ? { state: "notDownloaded" } : { state: "downloading", fraction: 0.42, bytes: 1213023558, total: 2888151330 })] },
    { id: "whisperTiny", title: "Whisper Tiny", badge: "Fastest · Lightest", summary: "Fastest and easiest on your PC, but trades recognition accuracy for its small footprint.", languageNote: "English-only model (base.en / tiny.en). Use Whisper Turbo or Cohere Transcribe for other languages.", recognizer: "whisper", hasCleanup: false, showsLanguagePicker: false, supported: true, ready: false, busy: false, hasData: false, englishOnly: true, updateAvailable: false,
      assets: [asset("whisperTinyEnglish", "Whisper tiny.en", 77704715, { state: "failed", message: "ggml-tiny.en.bin did not match its pinned checksum. Retry, or report the mismatch." })] },
  ] as UiState["engines"],
  languages: [["en", "English"], ["de", "German"], ["fr", "French"]],
  cohereAutoLanguage: "English",
  hotkeyDisplay: shortcuts ? "Right Alt" : "Ctrl+Alt+M",
  hotkeyIsDefault: !shortcuts,
  capturingHotkey: false,
  sketchHotkeyDisplay: "Ctrl+Alt+S",
  sketchHotkeyIsDefault: true,
  sketchHotkeyProblem: null,
  capturingSketchHotkey: false,
  rawHotkeyDisplay: shortcuts ? "Mouse back" : null,
  rawHotkeyProblem: null,
  capturingRawHotkey: false,
  hotkeyNote: shortcuts ? "On keyboards with AltGr, Right Alt types characters and won't start dictation. Pick Right Ctrl there." : null,
  rawHotkeyNote: null,
  captureError: null,
  itnAvailable: true,
  suggestions: [{ from: "Tori", to: "Tauri", count: 2, dismissed: false, appExe: "code.exe" }],
  correctionsSeen: 5,
  historyCount: 45,
  hasDictated: true,
  dictionaryHits: { a: 12, b: 3 },
  dictation: { phase: "idle", outcome: null, errorTitle: null, errorDetail: null, context: "general" },
  version: pkg.version,
  news: "0.4",
  // ?update previews the banner with notes as GitHub sends them.
  update: params.has("update")
    ? { version: "0.5.0", current: pkg.version, notes: "## [Download Quill-Setup.exe for Windows](https://github.com/valenxi0/Quill/releases/download/v0.5.0/Quill-Setup.exe)" }
    : null,
  updating: false,
  updateError: null,
};

const mics: InputDevice[] = [
  { id: "{0.0.1.00000000}.{457aaca4}", name: "Microphone (Scarlett Solo USB)", bluetooth: false, isMic: true },
  { id: "{0.0.1.00000000}.{9c1e22b0}", name: "Headset (WH-1000XM5 Hands-Free)", bluetooth: true, isMic: true },
];
const defaultMic = params.has("btdefault") ? mics[1]! : mics[0]!;

function microphones(saved: SavedDevice | null, avoid: boolean): Microphones {
  const found = saved && mics.find((m) => m.id === saved.id);
  if (found) return { devices: mics, using: found.name, missing: null, avoided: null };
  const missing = saved?.name ?? null;
  const other = mics.find((m) => m.isMic && !m.bluetooth);
  if (avoid && defaultMic.bluetooth && other) return { devices: mics, using: other.name, missing, avoided: defaultMic.name };
  return { devices: mics, using: defaultMic.name, missing, avoided: null };
}

const today = new Date();
const iso = (d: Date) => d.toLocaleDateString("sv");
const monday = new Date(today);
monday.setDate(today.getDate() - ((today.getDay() + 6) % 7) - 52 * 7);
const insights: Insights = {
  isEmpty: false, weekWords: 1840, weekSavedSeconds: 1980, wpm: 152,
  monthSavedSeconds: 7400, totalWords: 12480, since: "2026-08-02",
  apps: [],
  currentStreak: 6, longestStreak: 11,
  heatmap: Array.from({ length: 53 * 7 }, (_, i) => {
    const d = new Date(monday); d.setDate(monday.getDate() + i);
    const daysAgo = (today.getTime() - d.getTime()) / 86_400_000;
    const talked = iso(d) >= "2026-08-02" && (daysAgo < 6 || Math.sin(i * 0.9) > -0.6);
    return { date: iso(d), words: d > today || !talked ? 0 : 90 + Math.round(Math.abs(Math.sin(i * 1.7)) * 280), future: d > today };
  }),
  fillersRemoved: 214, dictionaryExpansions: 15, medianLatency: 0.42,
};

const talkedIn: [exe: string, name: string, words: number][] = [
  ["code.exe", "Visual Studio Code", 5200],
  ["slack.exe", "Slack", 3100],
  ["chrome.exe", "Google Chrome", 1400],
  ["discord.exe", "Discord", 960],
  ["notepad.exe", "Notepad", 300],
];

async function openAppIcons(): Promise<Map<string, string | null>> {
  try {
    const apps = (await (await fetch("/__quill_preview_apps")).json()) as KnownApp[];
    return new Map(apps.map((app) => [app.exe, app.icon ?? null]));
  } catch {
    console.warn("App icons are unavailable in this browser preview.");
    return new Map();
  }
}

const said: [exe: string, name: string, text: string][] = [
  ["outlook.exe", "Outlook", "Thanks for the notes. I'll send the updated budget by Friday."],
  ["code.exe", "Visual Studio Code", "Add a test for the empty list, then rename the helper."],
  ["discord.exe", "Discord", "running ten minutes late, start without me"],
  ["notepad.exe", "Notepad", "Groceries: oat milk, eggs, basil and two lemons."],
  ["chrome.exe", "Google Chrome", "Quiet cafés near the library that open before eight."],
  ["slack.exe", "Slack", "The new build is up. Can you try it before lunch?"],
];

function silence(seconds: number) {
  const bytes = seconds * 32000;
  const wav = new DataView(new ArrayBuffer(44 + bytes));
  const text = (at: number, s: string) => [...s].forEach((c, i) => wav.setUint8(at + i, c.charCodeAt(0)));
  text(0, "RIFF");
  wav.setUint32(4, 36 + bytes, true);
  text(8, "WAVEfmt ");
  wav.setUint32(16, 16, true);
  wav.setUint16(20, 1, true);
  wav.setUint16(22, 1, true);
  wav.setUint32(24, 16000, true);
  wav.setUint32(28, 32000, true);
  wav.setUint16(32, 2, true);
  wav.setUint16(34, 16, true);
  text(36, "data");
  wav.setUint32(40, bytes, true);
  return wav.buffer;
}

export async function installDevMock() {
  const wallpaper = params.get("wallpaper");
  if (wallpaper !== null) {
    document.documentElement.style.background =
      wallpaper === "bright" ? "#fff" : "radial-gradient(at 15% 20%, #ff8a3c, transparent 55%), radial-gradient(at 85% 75%, #17c3b2, transparent 55%), #3b4cc0";
  }
  const icons = await openAppIcons();
  insights.apps = talkedIn.map(([exe, name, words]) => ({ exe, name, words, icon: icons.get(exe) ?? null }));
  const history = [
    { id: "1", text: "Can we move the meeting to Thursday afternoon instead?", raw: "Um, can we move the meeting to, uh, Thursday afternoon instead?", level: "full", context: "chat", engine: "parakeetS1", appName: "Slack", appExe: "slack.exe", secondsSpoken: 3.1, releaseToPasteMs: 410, createdAt: new Date().toISOString() },
    { id: "2", text: "git commit -m \"fix the build\"", raw: "git commit dash m quote fix the build quote", level: "full", context: "terminal", engine: "parakeetS1", appName: "Windows Terminal", appExe: "WindowsTerminal.exe", secondsSpoken: 2.2, releaseToPasteMs: 180, createdAt: new Date(Date.now() - 11 * 60_000).toISOString() },
    { id: "3", text: "Translate this into French: the meeting is moved to Monday.", raw: "Translate this into French: the meeting is moved to Monday.", level: "full", context: "general", engine: "parakeetS1", appName: "Notepad", appExe: "notepad.exe", secondsSpoken: 2.4, releaseToPasteMs: 260, createdAt: new Date(Date.now() - 44 * 60_000).toISOString(), cleanupNote: "Kept your words: cleanup dropped words you said." },
    ...Array.from({ length: 42 }, (_, i) => {
      const [appExe, appName, text] = said[i % said.length]!;
      return {
        id: `f${i}`, text, raw: `um ${text.toLowerCase()}`, level: "light", context: "general", engine: "parakeetS1",
        appName, appExe, secondsSpoken: 2, releaseToPasteMs: 220, createdAt: new Date(Date.now() - (i + 1) * 3 * 3600_000).toISOString(),
      };
    }),
  ];
  mockWindows("settings");
  mockIPC((cmd, args) => {
    switch (cmd) {
      case "set_settings": {
        state.settings = (args as { settings: Settings }).settings;
        return null;
      }
      case "get_microphones": {
        const a = args as { inputDevice: SavedDevice | null; avoidBluetooth: boolean };
        return microphones(a.inputDevice, a.avoidBluetooth);
      }
      case "get_state": return { ...state };
      case "get_insights": return { ...insights };
      case "get_known_apps": return insights.apps;
      case "get_history": {
        const { query = "", limit = 20 } = (args ?? {}) as { query?: string; limit?: number };
        const words = query.toLowerCase().split(/\s+/).filter(Boolean);
        return history
          .filter((e) => words.every((w) => [e.text, e.raw, e.appName].join(" ").toLowerCase().includes(w)))
          .slice(0, Math.min(limit, 200))
          .map((e) => ({ ...e, hasRecording: state.settings.voiceDictation.historyAudio }));
      }
      case "count_recordings": return state.settings.voiceDictation.historyAudio ? history.length : 0;
      case "get_recording": return silence(3);
      case "count_expiring_history": {
        const days = { day: 1, week: 7, month: 30 }[(args as { keep: "day" | "week" | "month" }).keep];
        return history.filter((e) => Date.now() - Date.parse(e.createdAt) >= days * 86_400_000).length;
      }
      // ?reduced previews Windows' "Animation effects" turned off.
      case "animations_enabled": return !params.has("reduced");
      case "pill_style": return state.settings.voiceDictation.pillStyle;
      case "gpu_fallback": return params.has("gpucrash");
      case "parse_vocabulary_list":
        return (args as { text: string }).text.split(/[\n,]/).filter((l) => l.trim()).map((l) => {
          const [phrase = "", written = phrase] = l.split(/→|->/).map((s) => s.trim());
          return { id: crypto.randomUUID(), phrase, replacement: written, kind: "vocabulary", isEnabled: true, appExe: null };
        });
      case "test_vocabulary_entry": return "";
      case "redo_history": return { text: "Could we move the meeting to Thursday afternoon?", cleanupNote: "Kept some of your words: cleanup dropped a \"not\"." };
      case "clear_history":
        history.length = 0;
        state.historyCount = 0;
        return emit("history-changed", null).then(() => emit("state-changed", null));
      case "reset_insights":
        state.hasDictated = false;
        state.dictionaryHits = {};
        Object.assign(insights, {
          isEmpty: true, weekWords: 0, weekSavedSeconds: 0, wpm: 0, monthSavedSeconds: 0,
          totalWords: 0, since: null, apps: [], currentStreak: 0, longestStreak: 0,
          heatmap: insights.heatmap.map((day) => ({ ...day, words: 0 })),
          fillersRemoved: 0, dictionaryExpansions: 0, medianLatency: null,
        } satisfies Insights);
        return emit("state-changed", null);
      case "copy_text": return false; // Preview never changes the system clipboard.
      case "sketch_state": return null;
      case "check_for_updates": return state.update;
      // Native side effects are intentionally unavailable in browser previews.
      case "download_engine":
      case "download_asset":
      case "cancel_download":
      case "remove_engine":
      case "load_engine":
      case "retry_gpu":
      case "begin_hotkey_capture":
      case "cancel_hotkey_capture":
      case "reset_hotkey":
      case "sketch_action":
      case "open_microphone_settings":
      case "accept_suggestion":
      case "dismiss_suggestion":
      case "forget_corrections":
      case "hide_overlay":
      case "install_update":
      case "open_releases":
        console.debug("Preview skipped native action", cmd);
        return;
      default:
        if (cmd.startsWith("plugin:")) return;
        throw new Error("Missing Quill preview handler for " + cmd);
    }
  }, { shouldMockEvents: true });
  // Drive the overlay from the console: __quillEmit("dictation", {...}).
  (window as unknown as Record<string, unknown>).__quillEmit = (event: string, payload: unknown) => emit(event, payload);
}
