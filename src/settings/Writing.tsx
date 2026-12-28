import { useState } from "react";
import {
  AppWindow,
  Check,
  ClipboardText,
  CursorText,
  Hash,
  MagicWand,
  PaperPlaneRight,
  Plus,
  Quotes,
  Smiley,
  TerminalWindow,
  TextAa,
} from "@phosphor-icons/react";
import type { AppStyle, CleanupLevel } from "../lib/api";
import type { Ctx } from "./App";
import { AppIcon, AppScope, findApp, isAppName, scopeName, useKnownApps } from "./AppScope";
import { Group, More, toggle, type Setting } from "./setting";
import { selectedEngine } from "./SpeechModel";
import { Button, Card, Heading, Picker, radioKeys, Row, RowButton, Segmented, Sheet, ToggleRow, TrashButton, Warning } from "./ui";

export const STYLES: { value: CleanupLevel; label: string; example: string }[] = [
  { value: "verbatim", label: "Verbatim", example: "Um, so for Friday, we need, uh, the installer and a demo." },
  { value: "light", label: "Casual", example: "So for Friday we need the installer and a demo" },
  { value: "full", label: "Polished", example: "For Friday, we need the installer and a demo." },
  { value: "compose", label: "Compose", example: "Polished, and anything you list becomes a real list." },
];
export const styleName = (level: CleanupLevel | null) => STYLES.find((s) => s.value === level)?.label;

const cleansUp = (ctx: Ctx) => selectedEngine(ctx)?.hasCleanup ?? false;

function StyleCard({ ctx }: { ctx: Ctx }) {
  const value = ctx.state.settings.voiceDictation.cleanupLevel;
  const pick = (cleanupLevel: CleanupLevel) => ctx.saveVd({ cleanupLevel });
  if (!cleansUp(ctx)) {
    return (
      <Card>
        <Row
          icon={MagicWand}
          label="No styles with this speech model"
          detail={`${selectedEngine(ctx)?.title ?? "This model"} writes what it hears. Styles need Parakeet + S1-mini, on the Dictation page under More.`}
        />
      </Card>
    );
  }
  return (
    <Card role="radiogroup" aria-label="Style">
      <div onKeyDown={radioKeys(STYLES.map((s) => s.value), value, pick)}>
        {STYLES.map((s) => (
          <RowButton key={s.value} role="radio" aria-checked={s.value === value} tabIndex={s.value === value ? 0 : -1} onClick={() => pick(s.value)}>
            <RowButton.Icon mark={s.value === value && <Check size={18} className="text-glow" />} label="" />
            <RowButton.Text label={s.label} detail={s.example} />
          </RowButton>
        ))}
      </div>
    </Card>
  );
}

const style: Setting = {
  label: "Writing style",
  words: `cleanup s1-mini fillers um punctuation ${STYLES.map((s) => s.label).join(" ")}`,
  card: true,
  Row: StyleCard,
};

const perApp: Setting = {
  label: "Styles for specific apps",
  words: "per app discord slack different style add app",
  Row: ({ ctx }) => {
    const { appStyles, cleanupLevel } = ctx.state.settings.voiceDictation;
    const apps = useKnownApps();
    const [adding, setAdding] = useState(false);
    const save = (next: AppStyle[]) => ctx.saveVd({ appStyles: next });
    const disabled = !cleansUp(ctx);
    return (
      <>
        {appStyles.map((s) => {
          const name = scopeName(s.appExe, apps);
          const app = findApp(s.appExe, apps);
          return (
            <Row key={s.appExe} icon={AppWindow} mark={app?.icon ? <AppIcon app={app} /> : undefined} label={name}>
              <TrashButton label={`Remove ${name}`} onClick={() => save(appStyles.filter((x) => x !== s))} />
              <Picker
                label={`Style in ${name}`}
                disabled={disabled}
                value={s.level}
                options={STYLES}
                onChange={(level) => save(appStyles.map((x) => (x === s ? { ...x, level } : x)))}
              />
            </Row>
          );
        })}
        <Row icon={Plus} label={appStyles.length > 0 ? "Other apps use your main style" : "Every app uses your main style"}>
          <Button disabled={disabled} onClick={() => setAdding(true)}>
            Add app
          </Button>
        </Row>
        {adding && (
          <AppStyleSheet
            taken={appStyles.map((s) => s.appExe.toLowerCase())}
            initial={cleanupLevel === "light" ? "full" : "light"}
            onClose={() => setAdding(false)}
            onSave={(added) => {
              save([...appStyles, added]);
              setAdding(false);
            }}
          />
        )}
      </>
    );
  },
};

function AppStyleSheet({ taken, initial, onClose, onSave }: {
  taken: string[];
  initial: CleanupLevel;
  onClose: () => void;
  onSave: (style: AppStyle) => void;
}) {
  const [appExe, setAppExe] = useState<string | null>(null);
  const [level, setLevel] = useState<CleanupLevel>(initial);
  const isTaken = appExe !== null && taken.includes(appExe.toLowerCase());
  const valid = appExe !== null && isAppName(appExe) && !isTaken;
  return (
    <Sheet
      title="Style for an app"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" disabled={!valid} onClick={() => appExe && onSave({ appExe, level })}>
            Save
          </Button>
        </>
      }
    >
      <AppScope value={appExe} onChange={setAppExe} anyApp={false} />
      <span className="mb-1 block text-[13px] text-text-2">Style</span>
      <Segmented label="Style" value={level} onChange={setLevel} options={STYLES} />
      <p className="mt-2 text-[13px] text-text-2">{STYLES.find((s) => s.value === level)?.example}</p>
      {isTaken && <Warning>This app already has a style. Change it in the list.</Warning>}
    </Sheet>
  );
}

const TERMINAL_EXAMPLES: [string, string][] = [
  ["git commit dash m quote fix the build quote", 'git commit -m "fix the build"'],
  ["npm install dash dash save dash dev", "npm install --save-dev"],
  ["cd tilde slash projects", "cd ~/projects"],
];

const ADAPT_DETAIL = "Writes commands in terminals, and fits chat and email.";
const adapt: Setting = {
  ...toggle("adaptsToApp", MagicWand, "Adapt to the app", { detail: ADAPT_DETAIL, words: "terminal code slack teams discord outlook commands" }),
  Row: ({ ctx, label }) => {
    const [open, setOpen] = useState(false);
    return (
      <>
        <ToggleRow icon={MagicWand} label={label} detail={ADAPT_DETAIL} checked={ctx.state.settings.voiceDictation.adaptsToApp} onChange={(adaptsToApp) => ctx.saveVd({ adaptsToApp })}>
          <Button kind="plain" onClick={() => setOpen(true)}>
            Examples
          </Button>
        </ToggleRow>
        {open && (
          <Sheet title={label} width={520} onClose={() => setOpen(false)} footer={<Button onClick={() => setOpen(false)}>Done</Button>}>
            <p className="text-text-2">In a terminal, or a terminal pane in VS Code or Cursor, what you say is written as a command:</p>
            <dl className="my-3 flex flex-col gap-2 rounded-[8px] bg-fill px-3 py-2.5">
              {TERMINAL_EXAMPLES.map(([said, typed]) => (
                <div key={said}>
                  <dt className="text-[13px] text-text-2">"{said}"</dt>
                  <dd className="font-mono text-[13px]">{typed}</dd>
                </div>
              ))}
            </dl>
            <p className="text-text-2">
              In Slack, Teams, Discord and other chat apps, a one-line message drops its full stop. In Outlook and other mail apps, the greeting and sign-off
              get their own lines.
            </p>
          </Sheet>
        )}
      </>
    );
  },
};

const numbers: Setting = {
  ...toggle("writesNumbers", Hash, "Numbers as figures", { words: "digits dates currency itn" }),
  Row: ({ ctx, label }) => {
    const available = ctx.state.itnAvailable;
    return (
      <ToggleRow
        icon={Hash}
        label={label}
        detail={available ? undefined : "The number formatter isn't in this build."}
        disabled={!available}
        checked={available && ctx.state.settings.voiceDictation.writesNumbers}
        onChange={(writesNumbers) => ctx.saveVd({ writesNumbers })}
      />
    );
  },
};

const contractions: Setting = {
  ...toggle("formalRegister", Quotes, "Expand contractions", { words: "formal don't do not" }),
  Row: ({ ctx, label }) => (
    <ToggleRow
      icon={Quotes}
      label={label}
      detail={`Writes "don't" as "do not" in Polished and Compose.`}
      disabled={!cleansUp(ctx)}
      checked={ctx.state.settings.voiceDictation.formalRegister}
      onChange={(formalRegister) => ctx.saveVd({ formalRegister })}
    />
  ),
};

const LOWERCASE_DETAIL = 'Starts sentences in lowercase. Names and "I" keep their capitals.';
const lowercase: Setting = {
  ...toggle("lowercaseCasual", TextAa, "Lowercase Casual", { detail: LOWERCASE_DETAIL, words: "capitals capitalize capitalization uppercase all" }),
  Row: ({ ctx, label }) => (
    <ToggleRow
      icon={TextAa}
      label={label}
      detail={LOWERCASE_DETAIL}
      disabled={!cleansUp(ctx)}
      checked={ctx.state.settings.voiceDictation.lowercaseCasual}
      onChange={(lowercaseCasual) => ctx.saveVd({ lowercaseCasual })}
    />
  ),
};

const pressEnter = toggle("spokenEnter", PaperPlaneRight, 'Say "press enter" to send', { words: "submit command chat" });

const more = [
  adapt,
  toggle("fitsToCursor", CursorText, "Match the text around the cursor", { words: "lowercase space capital middle of a sentence" }),
  toggle("layoutCues", Smiley, "Spoken line breaks and emoji", { detail: 'Say "new line" or "thumbs up emoji".', words: "new paragraph" }),
  numbers,
  contractions,
  lowercase,
  toggle("splitsTerminalPastes", TerminalWindow, "Split long pastes in terminals", { words: "claude code codex placeholder" }),
  toggle("restoreClipboard", ClipboardText, "Put back what you copied", { words: "clipboard restore paste" }),
];

export const WRITING = [style, perApp, pressEnter, ...more];

export function Writing({ ctx }: { ctx: Ctx }) {
  return (
    <>
      <Heading>Style</Heading>
      <StyleCard ctx={ctx} />
      <Heading>Apps</Heading>
      <Group ctx={ctx} of={[perApp]} />
      <Group ctx={ctx} of={[pressEnter]} />
      <More ctx={ctx} page="writing" summary="App matching, numbers, emoji, contractions, lowercase, pasting" of={more} />
    </>
  );
}
