import { useRef, useState, type ClipboardEvent, type KeyboardEvent } from "react";
import { X } from "@phosphor-icons/react";
import { api, type VocabEntry } from "../lib/api";
import { AppScope, isAppName } from "./AppScope";
import { Button, cx, Sheet } from "./ui";

/** A word as Quill writes it, with everything it hears instead. Stored as one entry for each way it is heard. */
export interface Word {
  written: string;
  heard: string[];
  appExe: string | null;
  isEnabled: boolean;
  ids: string[];
}

export const newWord = (word: Partial<Word> = {}): Word => ({ written: "", heard: [], appExe: null, isEnabled: true, ids: [], ...word });

const key = (text: string) => text.toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");
const scope = (exe: string | null | undefined) => exe?.toLowerCase() ?? "";

export function wordsOf(vocabulary: VocabEntry[]): Word[] {
  const words = new Map<string, Word>();
  for (const entry of vocabulary.filter((e) => e.kind === "vocabulary")) {
    const at = `${scope(entry.appExe)}\n${entry.replacement}`;
    const word = words.get(at) ?? newWord({ written: entry.replacement, appExe: entry.appExe ?? null, isEnabled: false });
    words.set(at, word);
    word.ids.push(entry.id);
    word.isEnabled ||= entry.isEnabled;
    if (key(entry.phrase) !== key(entry.replacement)) word.heard.push(entry.phrase);
  }
  return [...words.values()];
}

/** `vocabulary` with `words` in it, in place of the entries they were read from and any other for the same phrase. */
export function withWords(vocabulary: VocabEntry[], words: Word[]): VocabEntry[] {
  const seen = new Set<string>();
  const added = words.flatMap(({ written, heard, appExe, isEnabled }) =>
    [written, ...heard].flatMap((phrase): VocabEntry[] => {
      const at = `${scope(appExe)}\n${key(phrase)}`;
      if (key(phrase) === "" || seen.has(at)) return [];
      seen.add(at);
      return [{ id: crypto.randomUUID(), phrase: phrase.trim(), replacement: written.trim(), kind: "vocabulary", isEnabled, appExe }];
    }),
  );
  const replaced = new Set(words.flatMap((w) => w.ids));
  return [...added, ...vocabulary.filter((e) => !replaced.has(e.id) && !(e.kind === "vocabulary" && seen.has(`${scope(e.appExe)}\n${key(e.phrase)}`)))];
}

const EVERYDAY = new Set(
  (
    "a about after again all also am an and any are around as ask asked at away back be because been before being best better big both but buy by call came can car change check cloud code come could day did do does done down each end even ever every eye far fast few file find first five for four from game get give go going good got great had hand hard has have he hear help her here him his home how i if in into is it its job just keep kind know large last late left let light like line list little live long look lot made make man many may me mean men might mind mine more most move much must my name need never new next night no not now of off okay old on once one only open or other our out over own page part people place plan play point put read ready real really right robots rock run said same saw say school see send set she should show side sign since site small so some soon sound start still stop such sure take talk tell ten test than thank that the their them then there these they thing things think this those three through time to today told too took top try turn two under until up us use used very wait walk want was watch water way we week well went were what when where which while white who why will win with word words work world would write wrong year yes yet you your"
  ).split(" "),
);
const isEveryday = (phrase: string) => EVERYDAY.has(phrase.trim().toLowerCase());

const BOX = "min-h-9 w-full rounded-[7px] border border-[#57575c] bg-well px-1.5 focus-within:border-glow focus-within:ring-1 focus-within:ring-glow";
const BARE = "selectable h-[26px] min-w-0 bg-transparent px-1 placeholder:text-[#8f939f] focus-visible:outline-none";

function Heard({ heard, written, example, onChange }: { heard: string[]; written: string; example: string; onChange: (heard: string[]) => void }) {
  const [draft, setDraft] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const take = (text: string) => {
    const phrases = text.split(/[,\n]/).map((p) => p.trim()).filter(Boolean);
    if (phrases.length > 0) onChange([...heard, ...phrases.filter((p, i) => ![...heard, ...phrases.slice(0, i)].some((h) => key(h) === key(p)))]);
    setDraft("");
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter" && draft.trim()) {
      e.preventDefault();
      take(draft);
    } else if (e.key === "Backspace" && draft === "" && heard.length > 0) {
      onChange(heard.slice(0, -1));
    }
  };
  return (
    <div className={cx(BOX, "flex cursor-text flex-wrap items-center gap-1 py-1")} onClick={(e) => e.target === e.currentTarget && input.current?.focus()}>
      {heard.map((phrase) => (
        <span key={phrase} className={cx("inline-flex h-[26px] max-w-full items-center rounded-[6px] pl-2 text-[13px]", isEveryday(phrase) ? "bg-alert/20 text-alert" : "bg-fill")}>
          <span className="truncate">{phrase}</span>
          <button
            type="button"
            aria-label={`Remove ${phrase}`}
            className="grid h-[26px] w-6 shrink-0 place-items-center rounded-[6px] opacity-75 hover:opacity-100"
            onClick={() => {
              onChange(heard.filter((h) => h !== phrase));
              input.current?.focus();
            }}
          >
            <X size={11} weight="bold" />
          </button>
        </span>
      ))}
      <input
        ref={input}
        aria-label={`What Quill hears instead of ${written || "the word"}`}
        spellCheck={false}
        placeholder={heard.length === 0 ? example : ""}
        value={draft}
        onChange={(e) => (e.target.value.includes(",") ? take(e.target.value) : setDraft(e.target.value))}
        onKeyDown={onKeyDown}
        onBlur={() => take(draft)}
        className={cx(BARE, "w-16 flex-1")}
      />
    </div>
  );
}

const isBlank = (word: Word) => word.written.trim() === "" && word.heard.length === 0;

interface Line extends Word {
  id: string;
}

const line = (word: Word): Line => ({ ...word, id: crypto.randomUUID() });
/** Ends with an empty line to type in. */
const withBlank = (lines: Line[]) => {
  const last = lines.at(-1);
  return last && isBlank(last) ? lines : [...lines, line(newWord())];
};

export function WordsSheet({ word, onClose, onSave }: { word?: Word; onClose: () => void; onSave: (words: Word[]) => void }) {
  const editing = word !== undefined && word.ids.length > 0;
  const [lines, setLines] = useState<Line[]>(() => (editing ? [line(word)] : withBlank(word ? [line(word)] : [])));
  const [appExe, setAppExe] = useState(word?.appExe ?? null);
  const put = (next: Line[]) => setLines(editing ? next : withBlank(next));
  const change = (id: string, part: Partial<Word>) => put(lines.map((l) => (l.id === id ? { ...l, ...part } : l)));

  const paste = async (e: ClipboardEvent, id: string) => {
    const text = e.clipboardData.getData("text").trim();
    if (editing || !/[\n,\t→]|->|=>/.test(text)) return;
    e.preventDefault();
    const pasted = wordsOf(await api.parseVocabularyList(text, appExe)).map((w) => line({ ...w, ids: [] }));
    setLines((now) => {
      const at = now.findIndex((l) => l.id === id);
      return withBlank([...now.slice(0, at), ...now.slice(at, at + 1).filter((l) => !isBlank(l)), ...pasted, ...now.slice(at + 1)]);
    });
  };

  const words = lines.filter((l) => l.written.trim() !== "").map(({ id: _, ...w }) => ({ ...w, appExe }));
  const incomplete = lines.some((l) => l.written.trim() === "" && l.heard.length > 0);
  const valid = words.length > 0 && !incomplete && (appExe === null || isAppName(appExe));
  const everyday = lines.flatMap((l) => l.heard.filter(isEveryday).map((phrase) => ({ phrase, written: l.written.trim() })))[0];
  const several = !editing && lines.some((l) => l.written.includes(","));
  return (
    <Sheet
      title={editing ? "Edit word" : "Add words"}
      width={560}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button kind="primary" disabled={!valid} onClick={() => onSave(words)}>
            {editing ? "Save" : `Add ${words.length} ${words.length === 1 ? "word" : "words"}`}
          </Button>
        </>
      }
    >
      <div className="mb-1.5 grid grid-cols-[190px_1fr_26px] gap-2 text-[13px] text-text-2" aria-hidden="true">
        <span>Quill writes</span>
        <span>When it hears (optional)</span>
      </div>
      <div className={cx("-mx-1 overflow-y-auto px-1 py-0.5", editing ? "min-h-10" : "h-[178px]")}>
        {lines.map((l, i) => (
          <div key={l.id} className="mb-2 grid grid-cols-[190px_1fr_26px] items-start gap-2">
            <label className={cx(BOX, "flex items-center py-1")}>
              <input
                aria-label="Quill writes"
                spellCheck={false}
                placeholder={i === 0 ? "Astra" : "Another word"}
                value={l.written}
                onChange={(e) => change(l.id, { written: e.target.value })}
                onPaste={(e) => paste(e, l.id)}
                className={cx(BARE, "w-full")}
              />
            </label>
            <Heard heard={l.heard} written={l.written.trim()} example={i === 0 ? "Aster, Astro" : ""} onChange={(heard) => change(l.id, { heard })} />
            {!editing && !isBlank(l) && (
              <button
                type="button"
                aria-label={`Remove ${l.written || "this line"}`}
                className="grid h-9 w-[26px] place-items-center rounded-[7px] text-text-2 hover:bg-fill hover:text-text"
                onClick={() => put(lines.filter((other) => other.id !== l.id))}
              >
                <X size={13} />
              </button>
            )}
          </div>
        ))}
      </div>
      <p aria-live="polite" className={cx("mt-1.5 mb-2 min-h-[38px] text-[13px]", everyday || incomplete || several ? "text-alert" : "text-text-2")}>
        {incomplete
          ? "Fill in what Quill should write on the left."
          : several
            ? "One word per line. What Quill hears by mistake goes on the right."
            : everyday
              ? `"${everyday.phrase}" is an everyday word. Every "${everyday.phrase.toLowerCase()}" you say would turn into ${everyday.written || "this word"}.`
              : editing
                ? "Press Enter or a comma after each thing it hears."
                : "Leave the right side empty to only teach the spelling. You can paste a whole list on the left."}
      </p>
      <AppScope value={appExe} onChange={setAppExe} inline />
    </Sheet>
  );
}
