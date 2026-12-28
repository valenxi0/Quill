import { useState } from "react";
import { ArrowsClockwise, ChartBar, ClockCounterClockwise, LinkSimple, Microphone, Power, Scroll, Timer } from "@phosphor-icons/react";
import { api, LINKS, type HistoryRetention } from "../lib/api";
import type { Ctx } from "./App";
import { Group, More, type Setting } from "./setting";
import { Button, CopyButton, Heading, Picker, Row, Sheet, ToggleRow } from "./ui";
import { WhatsNew } from "./WhatsNew";

const startAtLogin: Setting = {
  label: "Start at login",
  words: "launch startup windows sign in autostart tray",
  Row: ({ ctx, label }) => (
    <ToggleRow
      icon={Power}
      label={label}
      checked={ctx.state.settings.launchAtLogin}
      onChange={(launchAtLogin) => ctx.save({ ...ctx.state.settings, launchAtLogin })}
    />
  ),
};

const updates: Setting = {
  label: "Updates",
  words: "version check new release install",
  Row: ({ ctx }) => {
    const { version, update, updating, updateError } = ctx.state;
    const [checking, setChecking] = useState(false);
    const [result, setResult] = useState<string>();
    const [reading, setReading] = useState(false);
    const check = () => {
      setChecking(true);
      setResult(undefined);
      api
        .checkForUpdates()
        .then((found) => setResult(found ? undefined : "You have the latest version."))
        .catch((e) => setResult(String(e)))
        .finally(() => setChecking(false));
    };
    return (
      <Row icon={ArrowsClockwise} label={`Quill ${version}`} detail={update ? `Quill ${update.version} is ready to install.` : result} warning={update && updateError}>
        <Button kind="plain" onClick={() => (update ? api.openReleases() : setReading(true))}>
          What's new
        </Button>
        {reading && <WhatsNew ctx={ctx} onClose={() => setReading(false)} />}
        {update ? (
          <Button kind="primary" disabled={updating} onClick={() => api.installUpdate().catch(() => {})}>
            {updating ? "Updating…" : "Update"}
          </Button>
        ) : (
          <Button disabled={checking} onClick={check}>
            {checking ? "Checking…" : "Check for updates"}
          </Button>
        )}
      </Row>
    );
  },
};

const history: Setting = {
  label: "Transcript history",
  words: "privacy recent keep store past dictations",
  Row: ({ ctx, label }) => (
    <ToggleRow
      icon={ClockCounterClockwise}
      label={label}
      detail="Kept on this PC."
      checked={ctx.state.settings.voiceDictation.historyEnabled}
      onChange={(historyEnabled) => ctx.saveVd({ historyEnabled })}
    />
  ),
};

const recordings: Setting = {
  label: "Keep recordings",
  words: "audio voice sound save play listen history privacy storage",
  depends: { on: (ctx) => ctx.state.settings.voiceDictation.historyEnabled, within: history },
  Row: ({ ctx, label }) => {
    const [count, setCount] = useState(0);
    const flip = async (historyAudio: boolean) => {
      const kept = historyAudio ? 0 : await api.countRecordings();
      if (kept > 0) setCount(kept);
      else ctx.saveVd({ historyAudio });
    };
    return (
      <>
        <ToggleRow
          icon={Microphone}
          label={label}
          detail="Saves the audio with each transcript, on this PC. About 2 MB a minute."
          checked={ctx.state.settings.voiceDictation.historyAudio}
          onChange={flip}
        />
        {count > 0 && (
          <Confirm title="Stop keeping recordings?" action="Delete" onClose={() => setCount(0)} onConfirm={() => ctx.saveVd({ historyAudio: false })}>
            {count === 1 ? "The 1 recording" : `All ${count} recordings`} Quill kept will be deleted. The transcripts stay.
          </Confirm>
        )}
      </>
    );
  },
};

const RETENTION: { value: HistoryRetention; label: string }[] = [
  { value: "day", label: "A day" },
  { value: "week", label: "A week" },
  { value: "month", label: "A month" },
];
const rank = (r: HistoryRetention) => RETENTION.findIndex((o) => o.value === r);
const span = (r: HistoryRetention) => RETENTION[rank(r)]!.label.toLowerCase();

const retention: Setting = {
  label: "Delete history after",
  words: "transcripts recordings audio keep day week month privacy retention",
  depends: { on: (ctx) => ctx.state.settings.voiceDictation.historyEnabled, within: history },
  Row: ({ ctx, label }) => {
    const now = ctx.state.settings.voiceDictation.historyRetention;
    const [shorten, setShorten] = useState<{ keep: HistoryRetention; count: number } | null>(null);
    const pick = async (keep: HistoryRetention) => {
      const count = rank(keep) < rank(now) ? await api.countExpiringHistory(keep) : 0;
      if (count > 0) setShorten({ keep, count });
      else ctx.saveVd({ historyRetention: keep });
    };
    return (
      <>
        <Row icon={Timer} label={label}>
          <Picker label={label} value={now} options={RETENTION} onChange={pick} />
        </Row>
        {shorten && (
          <Confirm
            title={`Keep history for ${span(shorten.keep)}?`}
            action="Delete"
            onClose={() => setShorten(null)}
            onConfirm={() => ctx.saveVd({ historyRetention: shorten.keep })}
          >
            {shorten.count === 1 ? "1 entry" : `${shorten.count} entries`} older than {span(shorten.keep)} will be deleted.
          </Confirm>
        )}
      </>
    );
  },
};

const insights: Setting = {
  label: "Insights",
  words: "statistics counts streak words privacy reset",
  Row: ({ ctx, label }) => {
    const [asking, setAsking] = useState(false);
    return (
      <>
        <ToggleRow
          icon={ChartBar}
          label={label}
          detail="Counts words, seconds and apps. Never your words."
          checked={ctx.state.settings.voiceDictation.insightsEnabled}
          onChange={(insightsEnabled) => ctx.saveVd({ insightsEnabled })}
        >
          <Button onClick={() => setAsking(true)}>Reset</Button>
        </ToggleRow>
        {asking && (
          <Confirm title="Reset insights?" action="Reset" onClose={() => setAsking(false)} onConfirm={() => api.resetInsights()}>
            Totals, streaks and app counts are cleared. Your vocabulary and settings stay.
          </Confirm>
        )}
      </>
    );
  },
};

export function Confirm({ title, action, children, onClose, onConfirm }: {
  title: string;
  action: string;
  children: React.ReactNode;
  onClose: () => void;
  onConfirm: () => void;
}) {
  return (
    <Sheet
      title={title}
      width={380}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            kind="destructive"
            onClick={() => {
              onConfirm();
              onClose();
            }}
          >
            {action}
          </Button>
        </>
      }
    >
      <p className="text-text-2">{children}</p>
    </Sheet>
  );
}

const links: Setting = {
  label: "Links for Stream Deck and AutoHotkey",
  words: "launcher powertoys quill:// url command line start stop toggle",
  Row: ({ label }) => {
    const [open, setOpen] = useState(false);
    return (
      <>
        <Row icon={LinkSimple} label={label}>
          <Button onClick={() => setOpen(true)}>View</Button>
        </Row>
        {open && (
          <Sheet title="Start Quill from anywhere" onClose={() => setOpen(false)} footer={<Button onClick={() => setOpen(false)}>Done</Button>}>
            <p className="mb-3 text-text-2">
              Any launcher can open these links, or run Quill with <code className="font-mono text-[13px]">--start</code>,{" "}
              <code className="font-mono text-[13px]">--stop</code>, <code className="font-mono text-[13px]">--toggle</code> or{" "}
              <code className="font-mono text-[13px]">--cancel</code>.
            </p>
            {LINKS.map((link) => (
              <div key={link} className="flex items-center border-hairline py-1 [&+&]:border-t">
                <code className="selectable flex-1 font-mono text-[13px]">{link}</code>
                <CopyButton text={link} label={`Copy ${link}`} onCopy={api.copyText} />
              </div>
            ))}
          </Sheet>
        )}
      </>
    );
  },
};

const LICENSES: [string, string, string][] = [
  ["whisper.cpp, llama.cpp", "MIT", "Notices kept."],
  ["ONNX Runtime, sherpa-onnx", "MIT, Apache 2.0", "Notices kept."],
  ["text-processing-rs", "Apache 2.0", "LICENSE kept."],
  ["Parakeet TDT 0.6B v3", "CC BY 4.0", "By NVIDIA."],
  ["S1-mini by Superwhisper", "Apache 2.0", "Derived from Qwen3-0.6B. LICENSE and NOTICE are kept with the model."],
  ["Whisper tiny.en, base.en, large-v3-turbo", "MIT", "By OpenAI. Notice kept."],
  ["Cohere Transcribe 03-2026", "Apache 2.0", "By Cohere Labs. README kept with the weights."],
  ["Silero VAD", "MIT", "By Silero. Built into Quill to skip silence."],
  ["Hex", "MIT", "By Christopher Langton. The Dots recording pill is ported from its Dot scope."],
];

const licenses: Setting = {
  label: "Licenses",
  words: "open source credits notices mit apache",
  Row: ({ label }) => {
    const [open, setOpen] = useState(false);
    return (
      <>
        <Row icon={Scroll} label={label}>
          <Button onClick={() => setOpen(true)}>View</Button>
        </Row>
        {open && (
          <Sheet title={label} width={600} onClose={() => setOpen(false)} footer={<Button onClick={() => setOpen(false)}>Done</Button>}>
            <p className="mb-2 text-text-2">Quill ships the runtimes. You download the models yourself.</p>
            {LICENSES.map(([name, license, note]) => (
              <div key={name} className="border-hairline py-2 [&+&]:border-t">
                <p className="flex justify-between gap-3 font-medium">
                  {name} <span className="font-normal text-text-2">{license}</span>
                </p>
                <p className="text-[13px] text-text-2">{note}</p>
              </div>
            ))}
          </Sheet>
        )}
      </>
    );
  },
};

const app = [startAtLogin, updates];
const privacy = [history, recordings, retention, insights];
const more = [links, licenses];
export const GENERAL = [...app, ...privacy, ...more];

export function General({ ctx }: { ctx: Ctx }) {
  return (
    <>
      <Group ctx={ctx} of={app} />
      <Heading>Privacy</Heading>
      <Group ctx={ctx} of={privacy} />
      <p className="-mt-1 px-3.5 text-[13px] text-text-2">Everything runs on this PC. Quill goes online only to download models and check for updates.</p>
      <More ctx={ctx} page="settings" summary="Links and licenses" of={more} />
    </>
  );
}
