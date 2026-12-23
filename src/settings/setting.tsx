import { useRef, useState, type FunctionComponent, type ReactNode } from "react";
import { CaretDown, SlidersHorizontal, type Icon } from "@phosphor-icons/react";
import type { VoiceDictation } from "../lib/api";
import type { Ctx } from "./App";
import { prefersReducedMotion } from "./dither";
import { Card, cx, RowButton, ToggleRow } from "./ui";

export interface Setting {
  label: string;
  words: string;
  Row: FunctionComponent<{ ctx: Ctx; label: string }>;
  card?: boolean;
  depends?: { on: (ctx: Ctx) => boolean; within: Setting };
  changed?: (ctx: Ctx) => boolean;
}

type SwitchKey = { [K in keyof VoiceDictation]: VoiceDictation[K] extends boolean ? K : never }[keyof VoiceDictation];

export function toggle(key: SwitchKey, icon: Icon, label: string, { detail, words = "" }: { detail?: string; words?: string } = {}): Setting {
  return {
    label,
    words: `${detail ?? ""} ${words}`,
    changed: (ctx) => ctx.state.settings.voiceDictation[key] !== ctx.state.defaults[key],
    Row: ({ ctx }) => (
      <ToggleRow icon={icon} label={label} detail={detail} checked={ctx.state.settings.voiceDictation[key]} onChange={(on) => ctx.saveVd({ [key]: on })} />
    ),
  };
}

const isShown = (s: Setting, ctx: Ctx) => s.depends?.on(ctx) ?? true;

function Rows({ ctx, of }: { ctx: Ctx; of: Setting[] }) {
  return of.filter((s) => isShown(s, ctx)).map((s) => <s.Row key={s.label} ctx={ctx} label={s.label} />);
}

export function Group({ ctx, of }: { ctx: Ctx; of: Setting[] }) {
  return (
    <Card>
      <Rows ctx={ctx} of={of} />
    </Card>
  );
}

const FOLD_MS = 220;

function scrollFoldIntoView(button: HTMLElement, fold: HTMLElement) {
  const page = button.closest<HTMLElement>("[data-page]");
  if (!page) return;
  const view = page.getBoundingClientRect();
  const title = button.getBoundingClientRect();
  const height = fold.firstElementChild!.scrollHeight;
  const by = Math.min(title.bottom + height + 20 - view.bottom, title.top - view.top - parseFloat(getComputedStyle(page).paddingTop));
  if (by <= 0) return;
  const from = page.scrollTop;
  const start = performance.now();
  const step = (now: number) => {
    const done = prefersReducedMotion() ? 1 : Math.min(1, Math.max(0, (now - start) / FOLD_MS));
    page.scrollTop = from + by * (1 - (1 - done) ** 3);
    if (done < 1 && button.isConnected && button.ariaExpanded === "true") requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

const pagesWithMoreOpen = new Set<string>();

export function More({ ctx, page, summary, of }: { ctx: Ctx; page: string; summary: string; of: Setting[] }) {
  const [isOpen, setOpen] = useState(pagesWithMoreOpen.has(page));
  const fold = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLSpanElement>(null);
  const changed = of.filter((s) => s.changed?.(ctx)).length;
  const flip = () => {
    if (isOpen) pagesWithMoreOpen.delete(page);
    else pagesWithMoreOpen.add(page);
    setOpen(!isOpen);
    if (!isOpen) scrollFoldIntoView(button.current!.closest("button")!, fold.current!);
  };
  return (
    <Card>
      <RowButton aria-expanded={isOpen} aria-controls={`more-${page}`} onClick={flip}>
        <RowButton.Icon icon={SlidersHorizontal} label="" />
        <RowButton.Text label="More" detail={summary} />
        {changed > 0 && <span className="shrink-0 text-[13px] text-[#a9bcff] tabular-nums lit:text-text">{changed} changed</span>}
        <span ref={button} className="shrink-0 text-text-2 lit:text-text">
          <CaretDown size={15} className={cx("transition-[rotate] duration-200 ease-out-strong", isOpen && "rotate-180")} />
        </span>
      </RowButton>
      <div id={`more-${page}`} ref={fold} className="fold" data-open={isOpen || undefined} inert={!isOpen}>
        <div>
          <div className="border-t border-hairline">
            <Rows ctx={ctx} of={of} />
          </div>
        </div>
      </div>
    </Card>
  );
}

export interface SearchPage {
  title: string;
  settings: Setting[];
}

export function SearchResults({ ctx, query, pages }: { ctx: Ctx; query: string; pages: SearchPage[] }) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const found: ReactNode[] = [];
  for (const page of pages) {
    const hits = page.settings.filter((s) => {
      const text = `${page.title} ${s.label} ${s.words}`.toLowerCase();
      return words.every((w) => text.includes(w));
    });
    const shown = [...new Set(hits.map((s) => (isShown(s, ctx) ? s : s.depends!.within)))];
    if (shown.length === 0) continue;
    const rows = shown.filter((s) => !s.card);
    found.push(
      <section key={page.title} aria-label={page.title} className="flex flex-col gap-3.5">
        <h2 className="mt-2 -mb-1.5 px-3.5 text-[14px] text-text-2">{page.title}</h2>
        <Rows ctx={ctx} of={shown.filter((s) => s.card)} />
        {rows.length > 0 && <Group ctx={ctx} of={rows} />}
      </section>,
    );
  }
  return found.length > 0 ? found : <p className="px-3.5 py-4 text-text-2">Nothing matches "{query}".</p>;
}
