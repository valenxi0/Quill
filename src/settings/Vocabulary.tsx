import { useEffect, useState } from "react";
import { Ear, Lightbulb, PencilSimple, Plus, TextAa } from "@phosphor-icons/react";
import { api, type CorrectionPair, type KnownApp, type VocabEntry } from "../lib/api";
import type { Ctx } from "./App";
import { AppScope, isAppName, scopeName, useKnownApps } from "./AppScope";
import { Group, toggle, type Setting } from "./setting";
import { selectedEngine } from "./SpeechModel";
import { Button, Capsule, Card, IconButton, Picker, Row, Sheet, Switch, TextField, ToggleRow, TrashButton } from "./ui";
import { newWord, withWords, wordsOf, WordsSheet, type Word } from "./WordsSheet";

const newSnippet = (): VocabEntry => ({
  id: crypto.randomUUID(),
  phrase: "",
  replacement: "",
  kind: "snippet",
  isEnabled: true,
  appExe: null,
});

function saveEntry(ctx: Ctx, entry: VocabEntry) {
  const { vocabulary } = ctx.state.settings.voiceDictation;
  const known = vocabulary.some((e) => e.id === entry.id);
  ctx.saveVd({ vocabulary: known ? vocabulary.map((e) => (e.id === entry.id ? entry : e)) : [entry, ...vocabulary] });
}

const saveWords = (ctx: Ctx, words: Word[]) => ctx.saveVd({ vocabulary: withWords(ctx.state.settings.voiceDictation.vocabulary, words) });

const addWord: Setting = {
  label: "Add a word or phrase",
  words: "vocabulary dictionary snippet spelling name paste list import expand misheard",
  Row: ({ ctx, label }) => {
    const [sheet, setSheet] = useState<"words" | "snippet" | null>(null);
    const done = () => setSheet(null);
    return (
      <>
        <Row icon={Plus} label={label} detail="Names Quill gets wrong, and how to write them.">
          <Button kind="plain" title="A short phrase that types a longer text" onClick={() => setSheet("snippet")}>
            New snippet
          </Button>
          <Button onClick={() => setSheet("words")}>Add</Button>
        </Row>
        {sheet === "words" && (
          <WordsSheet
            onClose={done}
            onSave={(words) => {
              saveWords(ctx, words);
              done();
            }}
          />
        )}
        {sheet === "snippet" && (
          <SnippetSheet
            entry={newSnippet()}
            isNew
            onClose={done}
            onSave={(entry) => {
              saveEntry(ctx, entry);
              done();
            }}
          />
        )}
      </>
    );
  },
};

const times = (n: number) => (n === 1 ? "once" : n === 2 ? "twice" : `${n} times`);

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
        <WordsSheet
          word={newWord({ written: pair.to, heard: [pair.from], appExe })}
          onClose={() => setEditing(false)}
          onSave={(words) => {
            saveWords(ctx, words);
            dismiss();
            setEditing(false);
          }}
        />
      )}
    </>
  );
}

function WordRow({ ctx, word, apps }: { ctx: Ctx; word: Word; apps: KnownApp[] }) {
  const [editing, setEditing] = useState(false);
  const { vocabulary } = ctx.state.settings.voiceDictation;
  const { written, heard, ids } = word;
  const used = ids.reduce((sum, id) => sum + (ctx.state.dictionaryHits[id] ?? 0), 0);
  return (
    <>
      <Row
        icon={TextAa}
        label={
          <span className="flex items-center gap-2">
            <span className="truncate">{written}</span>
            {word.appExe && <Capsule>{scopeName(word.appExe, apps)}</Capsule>}
          </span>
        }
        detail={`${heard.length > 0 ? `When it hears ${heard.join(", ")}` : "Spelling only"}${used > 0 ? `. Used ${times(used)}` : ""}`}
      >
        <span className="flex">
          <IconButton label={`Edit ${written}`} icon={PencilSimple} onClick={() => setEditing(true)} />
          <TrashButton label={`Remove ${written}`} onClick={() => ctx.saveVd({ vocabulary: vocabulary.filter((e) => !ids.includes(e.id)) })} />
        </span>
        <Switch
          label={`Use ${written}`}
          checked={word.isEnabled}
          onChange={(isEnabled) => ctx.saveVd({ vocabulary: vocabulary.map((e) => (ids.includes(e.id) ? { ...e, isEnabled } : e)) })}
        />
      </Row>
      {editing && (
        <WordsSheet
          word={word}
          onClose={() => setEditing(false)}
          onSave={(words) => {
            saveWords(ctx, words);
            setEditing(false);
          }}
        />
      )}
    </>
  );
}

function SnippetRow({ ctx, entry, apps }: { ctx: Ctx; entry: VocabEntry; apps: KnownApp[] }) {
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
            <Capsule>Snippet</Capsule>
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
        <SnippetSheet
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
        detail="Hears every dictation a second time for up to 26 of your words. Uses more memory."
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
  const [selected, setFilter] = useState(EVERYTHING);
  const filter = scopes.length && (selected === ANYWHERE || scopes.includes(selected)) ? selected : EVERYTHING;
  if (selected !== filter) setFilter(filter);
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
          {wordsOf(shown).map((word) => (
            <WordRow key={word.ids[0]} ctx={ctx} word={word} apps={apps} />
          ))}
          {shown.filter((e) => e.kind === "snippet").map((entry) => (
            <SnippetRow key={entry.id} ctx={ctx} entry={entry} apps={apps} />
          ))}
        </Card>
      )}
      <Group ctx={ctx} of={[learn, listen]} />
    </>
  );
}

function SnippetSheet({ entry, isNew, onClose, onSave }: { entry: VocabEntry; isNew?: boolean; onClose: () => void; onSave: (e: VocabEntry) => void }) {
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
  return (
    <Sheet
      title={isNew ? "New snippet" : "Edit snippet"}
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
      <TextField label="When you say" value={draft.phrase} onChange={(phrase) => setDraft({ ...draft, phrase })} placeholder="my sign off" />
      <TextField
        label="Quill writes"
        value={draft.replacement}
        onChange={(replacement) => setDraft({ ...draft, replacement })}
        placeholder={"Best,\nAlex"}
        multiline
      />
      <AppScope value={draft.appExe ?? null} onChange={(appExe) => setDraft({ ...draft, appExe })} />
      <TextField label="Try it" value={sample} onChange={setSample} placeholder={`A sentence with "${draft.phrase || "the phrase"}"`} />
      {preview && <p className="selectable mb-1 rounded-[7px] bg-accent-soft px-2.5 py-1.5 whitespace-pre-wrap">{preview}</p>}
    </Sheet>
  );
}
