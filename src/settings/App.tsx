// The Settings window: a title bar, the sidebar with search, and one page.
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type FunctionComponent, type ReactNode } from "react";
import { BookOpenText, GearSix, House, MagnifyingGlass, Microphone, Power, TextAa, Warning as WarningIcon, type Icon } from "@phosphor-icons/react";
import { api, on, type Settings, type UiState, type VoiceDictation } from "../lib/api";
import { Dictation, DICTATION } from "./Dictation";
import { setSwell } from "./dither";
import { General, GENERAL } from "./General";
import { Home } from "./Home";
import { lensFilter } from "./lens";
import { Onboarding } from "./Onboarding";
import { useRowLight } from "./rowLight";
import { SearchResults, type SearchPage } from "./setting";
import { DownloadRow, GpuNotice, selectedEngine, SpeechModelRow } from "./SpeechModel";
import { TitleBar, useMaximized } from "./TitleBar";
import { Button, Card, cx, Row, Switch } from "./ui";
import { Vocabulary, VOCABULARY } from "./Vocabulary";
import { Writing, WRITING } from "./Writing";

export interface Ctx {
  state: UiState;
  save: (next: Settings) => void;
  saveVd: (patch: Partial<VoiceDictation>) => void;
}

function useQuill() {
  const [state, setState] = useState<UiState | null>(null);
  const refresh = useCallback(() => {
    api.getState().then(setState).catch(console.error);
  }, []);
  useEffect(() => {
    refresh();
    const un = on("state-changed", refresh);
    // Readiness also depends on things Windows changes (mic permission).
    const onFocus = () => refresh();
    window.addEventListener("focus", onFocus);
    return () => {
      un.then((f) => f());
      window.removeEventListener("focus", onFocus);
    };
  }, [refresh]);
  const save = useCallback((next: Settings) => {
    setState((s) => (s ? { ...s, settings: next } : s));
    api.setSettings(next).catch(console.error);
  }, []);
  return { state, save };
}

type PageId = "home" | "dictation" | "writing" | "vocabulary" | "settings";

const PAGES: { id: PageId; title: string; icon: Icon; Page: FunctionComponent<{ ctx: Ctx }> }[] = [
  { id: "home", title: "Home", icon: House, Page: Home },
  { id: "dictation", title: "Dictation", icon: Microphone, Page: Dictation },
  { id: "writing", title: "Writing", icon: TextAa, Page: Writing },
  { id: "vocabulary", title: "Vocabulary", icon: BookOpenText, Page: Vocabulary },
  { id: "settings", title: "Settings", icon: GearSix, Page: General },
];

const SEARCHED: SearchPage[] = [
  { title: "Dictation", settings: DICTATION },
  { title: "Writing", settings: WRITING },
  { title: "Vocabulary", settings: VOCABULARY },
  { title: "Settings", settings: GENERAL },
];

export default function App() {
  const { state, save } = useQuill();
  const [pageId, setPageId] = useState<PageId | null>(null);
  const [query, setQuery] = useState("");
  const maximized = useMaximized();

  useEffect(() => {
    api.animationsEnabled().then((on) => document.documentElement.classList.toggle("reduced-motion", !on));
  }, []);

  // Open on Dictation until the first dictation, then on Home.
  useEffect(() => {
    if (state && pageId === null) setPageId(state.hasDictated ? "home" : "dictation");
  }, [state, pageId]);

  if (!state || !pageId) {
    return (
      <Frame maximized={maximized}>
        <span />
      </Frame>
    );
  }

  const saveVd = (patch: Partial<VoiceDictation>) =>
    save({ ...state.settings, voiceDictation: { ...state.settings.voiceDictation, ...patch } });
  const ctx: Ctx = { state, save, saveVd };
  if (!state.settings.onboarded) {
    return (
      <Frame maximized={maximized}>
        <Onboarding ctx={ctx} />
      </Frame>
    );
  }
  const { title, Page } = PAGES.find((p) => p.id === pageId)!;
  const searching = query.trim() !== "";
  const go = (page: PageId) => {
    setPageId(page);
    setQuery("");
  };
  return (
    <Frame maximized={maximized}>
      <div className="flex min-h-0 flex-1">
        <Sidebar ctx={ctx} page={searching ? null : pageId} onPage={go} query={query} onQuery={setQuery} />
        <PageView key={searching ? "search" : pageId} title={searching ? "Search" : title} query={query}>
          {searching ? (
            <SearchResults ctx={ctx} query={query.trim()} pages={SEARCHED} />
          ) : (
            <>
              <Notices ctx={ctx} page={pageId} onPage={go} />
              <Page ctx={ctx} />
            </>
          )}
        </PageView>
      </div>
    </Frame>
  );
}

function Frame({ maximized, children }: { maximized: boolean; children: ReactNode }) {
  return (
    <div className={cx("relative flex h-screen flex-col", !maximized && "rim rounded-[8px]")}>
      <TitleBar maximized={maximized} />
      {children}
    </div>
  );
}

function PageView({ title, query, children }: { title: string; query: string; children: ReactNode }) {
  const scroller = useRef<HTMLDivElement>(null);
  useRowLight(scroller);
  useLayoutEffect(() => {
    scroller.current?.scrollTo(0, 0);
  }, [query]);
  return (
    <main className="relative mr-2 mb-2 flex min-w-0 flex-1 flex-col overflow-hidden rounded-[9px] border border-hairline bg-panel">
      <div className="page-head rim">
        <Lens />
        <h1 className="px-3.5 py-[9px] text-[18px] leading-6 font-semibold">{title}</h1>
      </div>
      <div ref={scroller} data-page className="page-body flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto *:shrink-0">
        {children}
      </div>
    </main>
  );
}

/** The glass of the floating page title. */
function Lens() {
  const id = `lens${useId().replace(/\W/g, "")}`;
  const glass = useRef<HTMLDivElement>(null);
  const [filter, setFilter] = useState("");
  useEffect(() => {
    const box = glass.current!;
    const resize = new ResizeObserver(() => {
      if (box.offsetWidth > 0) setFilter(lensFilter(id, box.offsetWidth, box.offsetHeight));
    });
    resize.observe(box);
    return () => resize.disconnect();
  }, [id]);
  return (
    <>
      <svg aria-hidden="true" className="absolute h-0 w-0" dangerouslySetInnerHTML={{ __html: filter }} />
      <div
        ref={glass}
        className="lens absolute inset-0 -z-10 rounded-[inherit] bg-[rgb(10_12_20/0.45)] shadow-[0_6px_18px_rgb(0_0_0/0.4),inset_0_0_12px_rgb(255_255_255/0.06)]"
        style={{ backdropFilter: filter ? `url(#${id}) saturate(1.4)` : "blur(5px)" }}
      />
    </>
  );
}

function Sidebar({ ctx, page, onPage, query, onQuery }: {
  ctx: Ctx;
  page: PageId | null;
  onPage: (page: PageId) => void;
  query: string;
  onQuery: (query: string) => void;
}) {
  const { state, save } = ctx;
  const { enabled } = state.settings;
  const status = !enabled ? "Off" : state.status.kind !== "ready" || state.status.hotkeyProblem ? "Needs attention" : state.status.engineLoading ? "Loading…" : "Ready";
  return (
    <nav aria-label="Settings pages" className="flex w-[204px] shrink-0 flex-col gap-0.5 overflow-y-auto px-2 pt-2 pb-2.5">
      <SearchField query={query} onQuery={onQuery} />
      {PAGES.map((p) => (
        <NavItem key={p.id} icon={p.icon} title={p.title} selected={p.id === page} onClick={() => onPage(p.id)} />
      ))}
      <div className="mt-auto flex flex-col gap-2 pt-3">
        {state.update && <UpdateCard state={state} />}
        <div className="flex items-center gap-2.5 border-t border-hairline pt-2.5 pr-1 pl-2.5">
          <span role="status" className={cx("flex-1", status === "Needs attention" && "text-alert")}>
            {status}
          </span>
          <Switch label="Quill" checked={enabled} onChange={(on) => save({ ...state.settings, enabled: on })} />
        </div>
      </div>
    </nav>
  );
}

function SearchField({ query, onQuery }: { query: string; onQuery: (query: string) => void }) {
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.key.toLowerCase() !== "k") return;
      // Not from under a dialog.
      if (document.querySelector("[role=dialog]")) return;
      e.preventDefault();
      field.current?.focus();
      field.current?.select();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  return (
    <label className="mb-2 flex h-[34px] shrink-0 items-center gap-[9px] rounded-[7px] border border-[rgb(255_255_255/0.14)] bg-[rgb(255_255_255/0.05)] px-[9px] text-text-2 focus-within:border-glow">
      <MagnifyingGlass size={16} className="shrink-0" />
      <input
        ref={field}
        aria-label="Search settings"
        placeholder="Search"
        value={query}
        onChange={(e) => onQuery(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onQuery("")}
        className="selectable min-w-0 flex-1 bg-transparent text-text placeholder:text-text-2 focus-visible:outline-none"
      />
      <kbd className="font-sans text-[12px] whitespace-nowrap">Ctrl K</kbd>
    </label>
  );
}

function NavItem({ icon: NavIcon, title, selected, onClick }: { icon: Icon; title: string; selected: boolean; onClick: () => void }) {
  const item = useRef<HTMLButtonElement>(null);
  useEffect(() => setSwell(item.current!, selected, { drifts: false }), [selected]);
  return (
    <button
      ref={item}
      type="button"
      aria-current={selected ? "page" : undefined}
      onClick={onClick}
      className={cx(
        "relative isolate flex h-9 shrink-0 items-center gap-[11px] overflow-hidden rounded-[7px] px-2.5 text-left outline-offset-[-2px]",
        selected ? "bg-[rgb(255_255_255/0.08)] font-medium shadow-edge" : "text-text-2 hover:bg-[rgb(255_255_255/0.05)] hover:text-text",
      )}
    >
      <NavIcon size={18} className={cx("shrink-0", selected && "text-glow")} />
      {title}
    </button>
  );
}

function UpdateCard({ state }: { state: UiState }) {
  return (
    <div className="flex flex-col gap-1.5 rounded-[9px] bg-accent-soft p-3 shadow-edge">
      <p className="font-medium">Quill {state.update!.version} is ready</p>
      <p className={cx("text-[13px]", state.updateError ? "text-alert" : "text-text-2")}>{state.updateError ?? "Your settings and models stay."}</p>
      <div className="mt-1 -mb-0.5 flex items-center gap-1">
        <Button kind="primary" disabled={state.updating} onClick={() => api.installUpdate().catch(() => {})}>
          {state.updating ? "Updating…" : "Update"}
        </Button>
        <Button kind="plain" onClick={() => api.openReleases()}>
          What's new
        </Button>
      </div>
    </div>
  );
}

/** Whatever keeps Quill from dictating, above the page, with its way out. */
function Notices({ ctx, page, onPage }: { ctx: Ctx; page: PageId; onPage: (page: PageId) => void }) {
  const { status, dictation, settings, engines } = ctx.state;
  const onDictation = page === "dictation";
  const alert = (label: ReactNode, detail?: ReactNode, action?: ReactNode) => (
    <Row mark={<WarningIcon size={18} className="text-alert" />} label={label} detail={detail}>
      {action}
    </Row>
  );
  const rows: [string, ReactNode][] = [];
  if (!settings.enabled) {
    rows.push([
      "off",
      <Row icon={Power} label="Quill is off" detail="The shortcut does nothing, and no model stays loaded.">
        <Button onClick={() => ctx.save({ ...settings, enabled: true })}>Turn on</Button>
      </Row>,
    ]);
  }
  if (status.kind === "micDenied") {
    rows.push(["mic", alert(status.title, status.detail, <Button onClick={() => api.openMicrophoneSettings()}>Open Windows Settings</Button>)]);
  } else if (status.kind === "micUnavailable") {
    rows.push(["mic", alert(status.title, status.detail)]);
  } else if ((status.kind === "modelsMissing" || status.kind === "unsupported") && !onDictation) {
    rows.push(["model", alert(status.title, undefined, <Button onClick={() => onPage("dictation")}>Open Dictation</Button>)]);
  }
  if (settings.enabled && status.hotkeyProblem) rows.push(["shortcut", alert("The shortcut doesn't work", status.hotkeyProblem)]);
  if (onDictation) {
    if (status.kind === "ready" && status.warmError && !status.engineLoading) {
      rows.push(["load", alert("The speech model failed to load", status.warmError, <Button onClick={() => api.loadEngine()}>Try again</Button>)]);
    }
    if (dictation.phase === "failed" && dictation.errorTitle) rows.push(["failed", alert(dictation.errorTitle, dictation.errorDetail)]);
    const selected = selectedEngine(ctx);
    if (selected && !selected.supported) rows.push(["choose", <SpeechModelRow ctx={ctx} label="Speech model" />]);
    const waiting = engines.filter((e) => e.supported && (e.busy || (e === selected && (!e.ready || e.updateAvailable))));
    for (const e of waiting) rows.push([e.id, <DownloadRow engine={e} />]);
  }
  return (
    <>
      {rows.length > 0 && (
        <Card>
          {rows.map(([key, row]) => (
            <div key={key} className="border-hairline [&+&]:border-t">
              {row}
            </div>
          ))}
        </Card>
      )}
      {onDictation && <GpuNotice />}
    </>
  );
}
