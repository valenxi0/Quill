// First-run setup: how it works, shortcut and mode, pick and download a
// speech model (required), done.
import { useState, type ReactNode } from "react";
import { Check, HandTap, Keyboard, Microphone, Power, ShieldCheck, Warning as WarningIcon, Waveform } from "@phosphor-icons/react";
import { api, type ActivationMode, type EngineView } from "../lib/api";
import { bytes } from "../lib/format";
import type { Ctx } from "./App";
import { CAPTURE_HINT, ShortcutKeys } from "./ShortcutKeys";
import { downloadedSize, selectedEngine, totalSize } from "./SpeechModel";
import { Button, Capsule, Card, cx, Heading, Keys, Progress, radioKeys, Row, RowButton, Segmented, ToggleRow, Warning } from "./ui";
import { STYLES } from "./Writing";

const STEPS = ["Welcome", "Shortcut", "Speech model", "Done"] as const;

export function Onboarding({ ctx }: { ctx: Ctx }) {
  const [step, setStep] = useState(0);
  const engine = selectedEngine(ctx);
  const engineChosen = !!engine && (engine.ready || engine.busy);
  const { capturingHotkey } = ctx.state;
  const finish = () => {
    if (capturingHotkey) api.cancelHotkeyCapture();
    ctx.save({ ...ctx.state.settings, onboarded: true, seenNews: ctx.state.news });
  };
  const canContinue = step === 1 ? !capturingHotkey : step === 2 ? engineChosen : true;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ol className="flex items-center gap-2 px-8 pt-3">
        {STEPS.map((label, i) => (
          <li key={label} aria-current={i === step ? "step" : undefined} className="flex items-center gap-2">
            <span
              className={cx(
                "grid h-[22px] w-[22px] place-items-center rounded-full text-[12px] font-medium",
                i < step ? "bg-accent" : i === step ? "bg-accent-soft ring-1 ring-glow" : "bg-fill text-text-2",
              )}
            >
              {i < step ? <Check size={12} weight="bold" /> : i + 1}
            </span>
            <span className={cx("text-[13px]", i === step ? "font-medium" : "text-text-2")}>{label}</span>
            {i < STEPS.length - 1 && <span className="mx-1 h-px w-8 bg-hairline" />}
          </li>
        ))}
      </ol>

      <main className="flex flex-1 flex-col gap-3.5 overflow-y-auto px-8 pt-6 pb-4 *:shrink-0">
        {step === 0 && <Welcome />}
        {step === 1 && <ShortcutStep ctx={ctx} />}
        {step === 2 && <ModelStep ctx={ctx} />}
        {step === 3 && <DoneStep ctx={ctx} engine={engine} />}
      </main>

      <footer className="flex items-center gap-3 border-t border-hairline px-8 py-4">
        {step > 0 && (
          <Button onClick={() => setStep(step - 1)} disabled={capturingHotkey}>
            Back
          </Button>
        )}
        <span className="flex-1 text-right text-[13px] text-text-2">{step === 2 && !engineChosen && "Download a speech model to continue."}</span>
        {step < STEPS.length - 1 ? (
          <Button kind="primary" disabled={!canContinue} onClick={() => setStep(step + 1)}>
            Continue
          </Button>
        ) : (
          <Button kind="primary" onClick={finish}>
            Finish
          </Button>
        )}
      </footer>
    </div>
  );
}

function Title({ children, sub }: { children: ReactNode; sub: ReactNode }) {
  return (
    <div className="mb-1">
      <h1 className="font-display text-[24px] font-semibold tracking-[-0.01em]">{children}</h1>
      <p className="mt-1 text-text-2">{sub}</p>
    </div>
  );
}

function Welcome() {
  return (
    <>
      <Title sub="Dictate anywhere on Windows. Setup takes about a minute.">Welcome to Quill</Title>
      <Card>
        <Row icon={Microphone} label="Hold a shortcut and speak" detail="In any app: email, chat, documents, even the terminal." />
        <Row
          icon={Waveform}
          label="Let go, and it's typed for you"
          detail="Quill writes what you said, cleans up the ums and false starts, and pastes it where you were typing."
        />
        <Row icon={ShieldCheck} label="Everything stays on this PC" detail="Speech is recognized on your computer. No audio or text is ever sent anywhere." />
      </Card>
    </>
  );
}

const MODES: { value: ActivationMode; label: string; detail: string }[] = [
  { value: "pushToTalk", label: "Push to talk", detail: "Hold the shortcut while you speak. Let go to finish." },
  { value: "toggle", label: "Toggle", detail: "Press the shortcut once to start and again to finish." },
  { value: "holdOrLock", label: "Hold or lock", detail: "Hold to speak, or tap twice to keep recording until you press it again." },
];

function ShortcutStep({ ctx }: { ctx: Ctx }) {
  const { capturingHotkey, captureError, hotkeyNote, settings } = ctx.state;
  const mode = settings.voiceDictation.activationMode;
  const pick = (activationMode: ActivationMode) => ctx.saveVd({ activationMode });
  return (
    <>
      <Title sub="Pick the keys you'll press to dictate, and how they work.">Your shortcut</Title>
      <Card>
        <Row
          icon={Keyboard}
          label="Shortcut"
          detail={
            capturingHotkey
              ? CAPTURE_HINT
              : "Click it to change it. Use at least one of Ctrl, Alt, Shift or Win plus a key, or a mouse side button, Right Ctrl or Right Alt alone."
          }
          warning={captureError ?? hotkeyNote}
        >
          <ShortcutKeys ctx={ctx} />
        </Row>
      </Card>
      <Heading>How should it work?</Heading>
      <Card role="radiogroup" aria-label="How should it work?">
        <div onKeyDown={radioKeys(MODES.map((m) => m.value), mode, pick)}>
          {MODES.map((m) => (
            <RowButton key={m.value} role="radio" aria-checked={m.value === mode} tabIndex={m.value === mode ? 0 : -1} onClick={() => pick(m.value)}>
              <RowButton.Icon mark={m.value === mode && <Check size={18} className="text-glow" />} label="" />
              <RowButton.Text label={m.label} detail={m.detail} />
            </RowButton>
          ))}
        </div>
      </Card>
      <p className="px-3.5 text-[13px] text-text-2">You can change both later in Settings. Press Esc twice within a second to cancel a dictation.</p>
    </>
  );
}

function ModelStep({ ctx }: { ctx: Ctx }) {
  const vd = ctx.state.settings.voiceDictation;
  const engines = ctx.state.engines.filter((e) => e.supported);
  return (
    <>
      <Title sub="Quill needs one. It downloads once and then runs offline. You can add or switch models later.">Choose a speech model</Title>
      <Card role="radiogroup" aria-label="Speech model">
        {engines.map((e) => (
          <ModelChoice key={e.id} engine={e} selected={e.id === vd.engine} onSelect={() => ctx.saveVd({ engine: e.id })} />
        ))}
      </Card>
      {selectedEngine(ctx)?.hasCleanup && (
        <>
          <Heading>Writing style</Heading>
          <Segmented label="Writing style" value={vd.cleanupLevel} onChange={(cleanupLevel) => ctx.saveVd({ cleanupLevel })} options={STYLES} />
          <p className="-mt-1.5 px-3.5 text-[13px] text-text-2">{STYLES.find((s) => s.value === vd.cleanupLevel)?.example}</p>
        </>
      )}
    </>
  );
}

function ModelChoice({ engine: e, selected, onSelect }: { engine: EngineView; selected: boolean; onSelect: () => void }) {
  const failed = e.assets.flatMap((a) => (a.state.state === "failed" ? [a.state.message] : []))[0];
  const total = totalSize(e.assets);
  const done = downloadedSize(e.assets);
  return (
    <div className={cx("border-hairline [&+&]:border-t", selected && "bg-lit")}>
      <RowButton role="radio" aria-checked={selected} onClick={onSelect}>
        <RowButton.Icon mark={selected && <Check size={18} className="text-glow" />} label="" />
        <RowButton.Text
          label={
            <span className="flex flex-wrap items-center gap-2">
              {e.title}
              <Capsule>{e.badge}</Capsule>
              {e.id === "parakeetS1" && <Capsule>Recommended</Capsule>}
            </span>
          }
          detail={e.summary}
        />
        <span className={cx("shrink-0 text-[13px]", e.ready ? "text-ok" : "text-text-2")}>{e.ready ? "Downloaded" : bytes(total)}</span>
      </RowButton>
      {selected && !e.ready && (
        <div className="pr-3.5 pb-3 pl-[45px] text-[13px]">
          {e.busy ? (
            <div className="flex items-center gap-3">
              <div className="flex-1 text-text-2">
                {e.assets.some((a) => a.state.state === "verifying")
                  ? "Checking the download…"
                  : `Downloading ${bytes(done)} of ${bytes(total)}. You can continue while it finishes.`}
                <Progress label={`Downloading ${e.title}`} fraction={done / total} />
              </div>
              <Button onClick={() => api.cancelDownload(e.id)}>Cancel</Button>
            </div>
          ) : (
            <>
              {e.assets.map((a) => (
                <p key={a.id} className="text-text-2">
                  {a.title}: {a.license}. {a.licenseNote}
                </p>
              ))}
              {failed && <Warning>{failed}</Warning>}
              <div className="mt-2">
                <Button kind="primary" onClick={() => api.downloadEngine(e.id)}>
                  {failed ? "Retry" : `Download ${bytes(total)}`}
                </Button>
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
}

function DoneStep({ ctx, engine }: { ctx: Ctx; engine: EngineView | undefined }) {
  const { status, hotkeyDisplay, settings } = ctx.state;
  const hold = settings.voiceDictation.activationMode !== "toggle";
  const ready = engine?.ready ?? false;
  return (
    <>
      <Title sub={ready ? "Quill is ready to use." : `Quill will be ready as soon as ${engine?.title ?? "your speech model"} finishes downloading.`}>
        You're all set
      </Title>
      <Card>
        <Row icon={HandTap} label="Try it now" detail={`Click into any text box, ${hold ? "hold" : "press"} the shortcut and speak. ${hold ? "Let go" : "Press it again"}, and your words appear.`}>
          <span className="flex gap-1">
            <Keys keys={hotkeyDisplay} />
          </span>
        </Row>
        {!ready && engine?.busy && (
          <div className="border-t border-hairline px-3.5 py-2">
            <Progress label={`Downloading ${engine.title}`} fraction={downloadedSize(engine.assets) / Math.max(1, totalSize(engine.assets))} />
          </div>
        )}
        <ToggleRow
          icon={Power}
          label="Start at login"
          detail="Quill waits in the tray, near the clock. Click its icon to open Settings."
          checked={settings.launchAtLogin}
          onChange={(launchAtLogin) => ctx.save({ ...settings, launchAtLogin })}
        />
      </Card>
      {(status.kind === "micDenied" || status.kind === "micUnavailable") && (
        <Card>
          <Row mark={<WarningIcon size={18} className="text-alert" />} label={status.title} detail={status.detail}>
            {status.kind === "micDenied" && <Button onClick={() => api.openMicrophoneSettings()}>Open Windows Settings</Button>}
          </Row>
        </Card>
      )}
    </>
  );
}
