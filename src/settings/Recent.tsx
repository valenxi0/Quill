// Recent dictations on Home: copy one, open it to see what Quill heard, or
// clean it up again in another style.
import { useEffect, useState, type MouseEvent } from "react";
import { CaretDown, ClockCounterClockwise, MagnifyingGlass, X } from "@phosphor-icons/react";
import { api, on, type CleanupLevel, type HistoryEntry, type KnownApp, type Redone } from "../lib/api";
import { shortWhen } from "../lib/format";
import type { Ctx } from "./App";
import { AppIcon, findApp, useKnownApps } from "./AppScope";
import { Confirm } from "./General";
import { Button, Capsule, Card, CopyButton, cx, Heading, IconButton, Picker, Row, RowField, Warning } from "./ui";
import { styleName, STYLES } from "./Writing";

const FEW = 6;
const PAGE = 20;
/** The most the backend returns. */
const MOST = 200;

export function Recent({ ctx }: { ctx: Ctx }) {
  const { settings, historyCount } = ctx.state;
  const { historyEnabled, historyRetention } = settings.voiceDictation;
  const apps = useKnownApps();
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  const [query, setQuery] = useState<string | null>(null);
  const [limit, setLimit] = useState(FEW);
  const [clearing, setClearing] = useState(false);
  const words = query?.trim() ?? "";
  const shown = words ? Math.max(limit, PAGE) : limit;
  useEffect(() => {
    if (!historyEnabled) return;
    let live = true;
    const load = () => api.getHistory(words, shown).then((found) => live && setEntries(found));
    load();
    const listening = on("history-changed", load);
    return () => {
      live = false;
      listening.then((stop) => stop());
    };
  }, [historyEnabled, historyCount, historyRetention, words, shown]);

  if (!historyEnabled) {
    return (
      <>
        <Heading>Recent</Heading>
        <Card>
          <Row icon={ClockCounterClockwise} label="History is off" detail="Turn it on to find and copy past dictations.">
            <Button onClick={() => ctx.saveVd({ historyEnabled: true })}>Turn on</Button>
          </Row>
        </Card>
      </>
    );
  }
  if (!entries) return <Heading>Recent</Heading>;
  const more = entries.length >= shown && shown < MOST && (words !== "" || shown < historyCount);
  return (
    <>
      <Heading right={historyCount > 0 && query === null && <IconButton label="Search history" icon={MagnifyingGlass} onClick={() => setQuery("")} />}>Recent</Heading>
      <Card>
        {query !== null && (
          <div className="flex items-center gap-2 px-3.5 py-2" onKeyDown={(e) => e.key === "Escape" && setQuery(null)}>
            <RowField label="Search transcripts and apps" autoFocus value={query} onChange={setQuery} />
            <IconButton label="Close search" icon={X} onClick={() => setQuery(null)} />
          </div>
        )}
        {entries.map((entry) => (
          <EntryRow key={entry.id} entry={entry} apps={apps} />
        ))}
        {entries.length === 0 && (
          <p className="border-hairline px-3.5 py-3 text-text-2 [div+&]:border-t">{words ? "No transcripts match." : "Each dictation shows up here."}</p>
        )}
      </Card>
      {(more || limit > FEW || historyCount > 0) && (
        <div className="-mt-1 flex items-center justify-end gap-2 px-1.5">
          {shown >= MOST && entries.length >= MOST && <p className="mr-auto pl-2 text-[13px] text-text-2">Showing the newest {MOST}. Search to find older ones.</p>}
          <Button kind="plain" onClick={() => setClearing(true)}>
            Clear all
          </Button>
          {limit > FEW && (
            <Button kind="plain" onClick={() => setLimit(FEW)}>
              Show fewer
            </Button>
          )}
          {more && (
            <Button kind="plain" onClick={() => setLimit(Math.min(MOST, shown < PAGE ? PAGE : shown + PAGE))}>
              Show more
            </Button>
          )}
        </div>
      )}
      {clearing && (
        <Confirm title="Clear history?" action="Clear" onClose={() => setClearing(false)} onConfirm={() => api.clearHistory()}>
          {historyCount === 1 ? "The 1 transcript" : `All ${historyCount} transcripts`} Quill kept will be deleted.
        </Confirm>
      )}
    </>
  );
}

function EntryRow({ entry, apps }: { entry: HistoryEntry; apps: KnownApp[] }) {
  const [open, setOpen] = useState(false);
  const app = findApp(entry.appExe, apps) ?? { exe: entry.appExe, name: entry.appName };
  const flip = (e: MouseEvent) => {
    // Selecting text or using a control isn't asking to fold the row.
    if (getSelection()?.isCollapsed === false || (e.target as Element).closest("button, select")) return;
    setOpen(!open);
  };
  return (
    <div data-row className="group/row relative isolate overflow-hidden border-hairline transition-[background-color] duration-[120ms] data-lit:bg-lit [div+&]:border-t" onClick={flip}>
      <div className={cx("flex min-h-[46px] gap-[13px] px-3.5 py-[7px]", open ? "items-start" : "items-center")}>
        <span className={cx("flex w-[22px] shrink-0 justify-center", open && "mt-1")} title={app.name}>
          <AppIcon app={app} />
        </span>
        <span className={cx("min-w-0 flex-1", open ? "selectable mt-[5px] whitespace-pre-wrap" : "truncate")}>{entry.text}</span>
        <span className={cx("shrink-0 text-text-2 tabular-nums lit:text-text", open && "mt-[5px]")}>{shortWhen(entry.createdAt)}</span>
        <span className="-mr-1.5 flex shrink-0">
          <CopyButton text={entry.text} onCopy={api.copyText} />
          <button
            type="button"
            aria-label={open ? "Show less" : "Show what Quill heard"}
            aria-expanded={open}
            onClick={() => setOpen(!open)}
            className="grid h-[30px] w-[26px] place-items-center rounded-[7px] text-text-2 hover:bg-fill lit:text-text"
          >
            <CaretDown size={13} className={cx("transition-[rotate] duration-150 ease-out-strong", open && "rotate-180")} />
          </button>
        </span>
      </div>
      {open && <Details entry={entry} />}
    </div>
  );
}

function Details({ entry }: { entry: HistoryEntry }) {
  const [redo, setRedo] = useState<{ level: CleanupLevel; done?: Redone; error?: string } | null>(null);
  const heard = entry.raw.trim();
  const redoAs = (level: CleanupLevel) => {
    setRedo({ level });
    api
      .redoHistory(entry.id, level)
      .then((done) => setRedo({ level, done }))
      .catch((e) => setRedo({ level, error: String(e) }));
  };
  const style = styleName(entry.level);
  return (
    <div className="flex flex-col gap-1.5 pr-3.5 pb-3 pl-[49px] text-[13px] text-text-2">
      {heard && heard !== entry.text.trim() && (
        <p className="selectable whitespace-pre-wrap">
          <span className="text-text">Heard:</span> {heard}
        </p>
      )}
      {entry.cleanupNote && <p>{entry.cleanupNote}</p>}
      <div className="flex min-h-[30px] items-center gap-2">
        <span>{entry.appName}</span>
        {style && <Capsule>{style}</Capsule>}
        {heard && (
          <span className="ml-auto text-text">
            <Picker<CleanupLevel | "">
              label="Redo in another style"
              value=""
              options={[{ value: "", label: "Redo as…" }, ...STYLES]}
              onChange={(level) => level && redoAs(level)}
            />
          </span>
        )}
      </div>
      {redo && (
        <div className="rounded-[8px] bg-accent-soft px-3 py-2" aria-live="polite">
          {redo.error ? (
            <Warning>{redo.error}</Warning>
          ) : !redo.done ? (
            <p>Cleaning up as {styleName(redo.level)}…</p>
          ) : (
            <>
              <p className="selectable text-[14px] whitespace-pre-wrap text-text">{redo.done.text}</p>
              {redo.done.cleanupNote && <p className="mt-1">{redo.done.cleanupNote}</p>}
              <p className="mt-1">Copied as {styleName(redo.level)}. Paste it with Ctrl+V.</p>
            </>
          )}
        </div>
      )}
    </div>
  );
}
