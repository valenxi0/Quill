// The Vocabulary page: words Quill should spell your way, phrases that expand,
// and what it learned from your fixes.
import { useEffect, useState } from "react";
import { Ear, Lightbulb, PencilSimple, Plus, TextAa } from "@phosphor-icons/react";
import { api, type CorrectionPair, type EntryKind, type KnownApp, type VocabEntry } from "../lib/api";
import type { Ctx } from "./App";
import { AppScope, isAppName, scopeName, useKnownApps } from "./AppScope";
import { Group, toggle, type Setting } from "./setting";
import { selectedEngine } from "./SpeechModel";
import { Button, Capsule, Card, IconButton, Picker, ROW, Row, RowField, Segmented, Sheet, Switch, TextField, ToggleRow, TrashButton } from "./ui";

const newEntry = (entry: Partial<VocabEntry> = {}): VocabEntry => ({
  id: crypto.randomUUID(),
  phrase: "",
  replacement: "",
  kind: "vocabulary",
  isEnabled: true,
  appExe: null,
  ...entry,
});

/** Add an entry, or save changes to one. */
function saveEntry(ctx: Ctx, entry: VocabEntry) {
  const { vocabulary } = ctx.state.settings.voiceDictation;
  const known = vocabulary.some((e) => e.id === entry.id);
  ctx.saveVd({ vocabulary: known ? vocabulary.map((e) => (e.id === entry.id ? entry : e)) : [entry, ...vocabulary] });
}

const addWord: Setting = {
  label: "Add a word or phrase",
  words: "vocabulary dictionary snippet spelling name paste list import expand",
  Row: ({ ctx, label }) => {
    const [draft, setDraft] = useState<VocabEntry | null>(null);
    const [sheet, setSheet] = useState<"entry" | "list" | null>(null);
    const done = () => {
      setDraft(null);
      setSheet(null);
    };
    const save = (entry: VocabEntry) => {
      saveEntry(ctx, entry);
      done();
    };
    const complete = draft && draft.phrase.trim() !== "" && draft.replacement.trim() !== "";
    return (
      <>
        {draft && sheet === null ? (
          <form
            data-row
            className={ROW}
            onSubmit={(e) => {
              e.preventDefault();
              if (complete) save(draft);
            }}
            onKeyDown={(e) => e.key === "Escape" && done()}
          >
            <RowField label="When you say" autoFocus value={draft.phrase} onChange={(phrase) => setDraft({ ...draft, phrase })} />
            <RowField label="Quill writes" value={draft.replacement} onChange={(replacement) => setDraft({ ...draft, replacement })} />
            <Button kind="plain" title="Snippets, one app only, and a test" onClick={() => setSheet("entry")}>
              More…
            </Button>
            <Button kind="primary" type="submit" disabled={!complete}>
              Save
            </Button>
          </form>
        ) : (
          <Row icon={Plus} label={label}>
            <Button kind="plain" onClick={() => setSheet("list")}>
              Paste a list
            </Button>
            <Button onClick={() => setDraft(newEntry())}>Add</Button>
          </Row>
        )}
        {draft && sheet === "entry" && <EntrySheet entry={draft} isNew onClose={done} onSave={save} />}
        {sheet === "list" && (
          <PasteListSheet
            onClose={done}
            onImport={(entries) => {
              ctx.saveVd({ vocabulary: [...entries, ...ctx.state.settings.voiceDictation.vocabulary] });
              done();
            }}
          />
        )}
      </>
    );
  },
};

const times = (n: number) => (n === 1 ? "once" : n === 2 ? "twice" : `${n} times`);

/** A word you keep fixing, offered for the vocabulary. */
function SuggestionRow({ ctx, pair, apps }: { ctx: Ctx; pair: CorrectionPair; apps: KnownApp[] }) {
  const [editing, setEditing] = useState(false);
  const appExe = pair.appExe ?? null;
  const dismiss = () => api.dismissSuggestion(pair.from, pair.to, appExe);
  return (
    <>
      <Row icon={Lightbulb} label={pair.to} detail={`You fixed "${pair.from}" to this ${times(pair.count)}${appExe ? ` in ${scopeName(appExe, apps)}` : ""}.`}>
        <Button kind="plain" onClick={dismiss}>
          Not now
        </Button>
        <Button onClick={() => setEditing(true)}>Add it</Button>
      </Row>
      {editing && (
        <EntrySheet
          entry={newEntry({ phrase: pair.from, replacement: pair.to, appExe })}
          isNew
          onClose={() => setEditing(false)}
          onSave={(entry) => {
            saveEntry(ctx, entry);
            dismiss();
            setEditing(false);
          }}
        />
      )}
    </>
  );
}

function EntryRow({ ctx, entry, apps }: { ctx: Ctx; entry: VocabEntry; apps: KnownApp[] }) {
  const [editing, setEditing] = useState(false);
  const written = entry.replacement.replace(/\s*\n\s*/g, " ");
  const used = ctx.state.dictionaryHits[entry.id] ?? 0;
  return (
    <>
      <Row
        icon={TextAa}
        label={
          <span className="flex items-center gap-2">
            <span className="truncate">{written}</span>
            {entry.kind === "snippet" && <Capsule>Snippet</Capsule>}
            {entry.appExe && <Capsule>{scopeName(entry.appExe, apps)}</Capsule>}
          </span>
        }
        detail={`When you say "${entry.phrase}"${used > 0 ? `. Used ${times(used)}` : ""}`}
      >
        <span className="flex">
          <IconButton label={`Edit ${written}`} icon={PencilSimple} onClick={() => setEditing(true)} />
          <TrashButton
            label={`Remove ${written}`}
            onClick={() => ctx.saveVd({ vocabulary: ctx.state.settings.voiceDictation.vocabulary.filter((e) => e.id !== entry.id) })}
          />
        </span>
        <Switch label={`Use ${written}`} checked={entry.isEnabled} onChange={(isEnabled) => saveEntry(ctx, { ...entry, isEnabled })} />
      </Row>
      {editing && (
        <EntrySheet
          entry={entry}
          onClose={() => setEditing(false)}
          onSave={(next) => {
            saveEntry(ctx, next);
            setEditing(false);
          }}
        />
      )}
    </>
  );
}

const LEARN = "Fix a word twice and Quill offers to add it.";
const learn: Setting = {
  ...toggle("learnsCorrections", Lightbulb, "Learn from corrections", { detail: LEARN, words: "fix suggestions forget privacy" }),
  Row: ({ ctx, label }) => {
    const seen = ctx.state.correctionsSeen;
    return (
      <ToggleRow
        icon={Lightbulb}
        label={label}
        detail={seen > 0 ? `${LEARN} ${seen} ${seen === 1 ? "fix" : "fixes"} seen so far.` : LEARN}
        checked={ctx.state.settings.voiceDictation.learnsCorrections}
        onChange={(learnsCorrections) => ctx.saveVd({ learnsCorrections })}
      >
        {seen > 0 && (
          <Button title="Forget every word pair Quill noticed" onClick={() => api.forgetCorrections()}>
            Forget all
          </Button>
        )}
      </ToggleRow>
    );
  },
};

const listen: Setting = {
  ...toggle("vocabularyBoost", Ear, "Listen for these words", { words: "experimental hotwords boost recognize parakeet names" }),
  Row: ({ ctx, label }) => {
    const recognizer = selectedEngine(ctx)?.recognizer;
    if (recognizer !== "parakeet") {
      return (
        <Row
          icon={Ear}
          label={label}
          detail={recognizer === "whisper" ? "Whisper always does, before each dictation." : "Not with Cohere. Quill corrects your words after it recognizes them."}
        />
      );
    }
    const on = ctx.state.settings.voiceDictation.vocabularyBoost;
    return (
      <ToggleRow
        icon={Ear}
        label={label}
        detail="Experimental. Hears up to 26 of your words better, but can miss others after a long pause."
        warning={on && ctx.state.status.hotwordsUnavailable && "Not available on this PC."}
        checked={on}
        onChange={(vocabularyBoost) => ctx.saveVd({ vocabularyBoost })}
      />
    );
  },
};

export const VOCABULARY = [addWord, learn, listen];

const EVERYTHING = "*";
const ANYWHERE = "";

export function Vocabulary({ ctx }: { ctx: Ctx }) {
  const { vocabulary } = ctx.state.settings.voiceDictation;
  const apps = useKnownApps();
  const scopes = [...new Set(vocabulary.flatMap((e) => (e.appExe ? [e.appExe] : [])))];
  const [filter, setFilter] = useState(EVERYTHING);
  const shown = vocabulary.filter((e) => filter === EVERYTHING || (e.appExe ?? ANYWHERE) === filter);
  return (
    <>
      <Card>
        <addWord.Row ctx={ctx} label={addWord.label} />
        {ctx.state.suggestions.map((pair) => (
          <SuggestionRow key={`${pair.appExe ?? ""}:${pair.from}:${pair.to}`} ctx={ctx} pair={pair} apps={apps} />
        ))}
      </Card>
      {scopes.length > 0 && (
        <div className="-mb-2 flex justify-end pr-3.5">
          <Picker
            label="Show words for"
            value={filter}
            onChange={setFilter}
            options={[
              { value: EVERYTHING, label: "Every word" },
              { value: ANYWHERE, label: "Words for all apps" },
              ...scopes.map((exe) => ({ value: exe, label: `Only ${scopeName(exe, apps)}` })),
            ]}
          />
        </div>
      )}
      {shown.length > 0 && (
        <Card>
          {shown.map((entry) => (
            <EntryRow key={entry.id} ctx={ctx} entry={entry} apps={apps} />
          ))}
        </Card>
      )}
      <Group ctx={ctx} of={[learn, listen]} />
    </>
  );
}

function EntrySheet({ entry, isNew, onClose, onSave }: { entry: VocabEntry; isNew?: boolean; onClose: () => void; onSave: (e: VocabEntry) => void }) {
  const [draft, setDraft] = useState(entry);
  const [sample, setSample] = useState("");
  const [preview, setPreview] = useState("");
  useEffect(() => {
    const text = sample || draft.phrase;
    if (!text.trim()) return setPreview("");
    let live = true;
    api.testVocabularyEntry(draft, text).then((result) => live && setPreview(result));
    return () => {
      live = false;
    };
  }, [draft, sample]);
  const valid = draft.phrase.trim() !== "" && draft.replacement.trim() !== "" && (draft.appExe == null || isAppName(draft.appExe));
  const snippet = draft.kind === "snippet";
  return (
    <Sheet
      title={isNew ? "New word or phrase" : "Edit"}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" disabled={!valid} onClick={() => onSave(draft)}>
            Save
          </Button>
        </>
      }
    >
      <div className="mb-3">
        <Segmented<EntryKind>
          label="Kind"
          value={draft.kind}
          onChange={(kind) => setDraft({ ...draft, kind })}
          options={[
            { value: "vocabulary", label: "Word" },
            { value: "snippet", label: "Snippet" },
          ]}
        />
      </div>
      <TextField label="When you say" value={draft.phrase} onChange={(phrase) => setDraft({ ...draft, phrase })} placeholder={snippet ? "my sign off" : "mac island"} />
      <TextField
        label="Quill writes"
        value={draft.replacement}
        onChange={(replacement) => setDraft({ ...draft, replacement })}
        placeholder={snippet ? "Best,\nAlex" : "Nano"}
        multiline={snippet}
      />
      <AppScope value={draft.appExe ?? null} onChange={(appExe) => setDraft({ ...draft, appExe })} />
      <TextField label="Try it" value={sample} onChange={setSample} placeholder={`A sentence with "${draft.phrase || "the phrase"}"`} />
      {preview && <p className="selectable mb-1 rounded-[7px] bg-accent-soft px-2.5 py-1.5 whitespace-pre-wrap">{preview}</p>}
    </Sheet>
  );
}

function PasteListSheet({ onClose, onImport }: { onClose: () => void; onImport: (e: VocabEntry[]) => void }) {
  const [text, setText] = useState("");
  const [parsed, setParsed] = useState<VocabEntry[]>([]);
  const [appExe, setAppExe] = useState<string | null>(null);
  useEffect(() => {
    let current = true;
    setParsed([]);
    api.parseVocabularyList(text, appExe).then((entries) => {
      if (current) setParsed(entries);
    });
    return () => {
      current = false;
    };
  }, [text, appExe]);
  return (
    <Sheet
      title="Paste a list"
      width={500}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" disabled={parsed.length === 0 || (appExe != null && !isAppName(appExe))} onClick={() => onImport(parsed)}>
            Add {parsed.length} {parsed.length === 1 ? "word" : "words"}
          </Button>
        </>
      }
    >
      <p className="mb-2 text-text-2">
        One per line, or separated by commas. Write <code className="font-mono text-[13px]">spoken → written</code> to choose the spelling. Duplicates are
        skipped.
      </p>
      <TextField label="Words" value={text} onChange={setText} multiline mono placeholder={"Kubernetes, Tauri\nmac island → Nano"} />
      <AppScope value={appExe} onChange={setAppExe} />
      {parsed.length > 0 && (
        <div className="mb-1 max-h-[140px] overflow-auto rounded-[7px] bg-fill px-2.5 py-1.5 text-[13px]">
          {parsed.map((e) => (
            <div key={e.id}>{e.phrase === e.replacement ? e.phrase : `${e.phrase} → ${e.replacement}`}</div>
          ))}
        </div>
      )}
    </Sheet>
  );
}
