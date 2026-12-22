// Home: your week in numbers, recent dictations, and where you talk.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ChartBar, Waveform } from "@phosphor-icons/react";
import { api, type Insights } from "../lib/api";
import { compact, duration, monthDay, weekday } from "../lib/format";
import type { Ctx } from "./App";
import { AppIcon } from "./AppScope";
import { paintColumn, paintShare } from "./dither";
import { Recent } from "./Recent";
import { Button, Card, cx, Heading, Row } from "./ui";

export function Home({ ctx }: { ctx: Ctx }) {
  const [insights, setInsights] = useState<Insights | null>(null);
  useEffect(() => {
    api.getInsights().then(setInsights).catch(console.error);
  }, [ctx.state]);
  if (!insights) return null;
  const counting = ctx.state.settings.voiceDictation.insightsEnabled;
  const counted = !insights.isEmpty;
  return (
    <>
      {counted ? (
        <Week insights={insights} />
      ) : (
        <Card>
          {counting ? (
            <Row icon={Waveform} label="Your first dictation starts the count" detail={`Hold ${ctx.state.hotkeyDisplay}, speak, and let go.`} />
          ) : (
            <Row icon={ChartBar} label="Insights are off" detail="Turn them on to count words, seconds and apps.">
              <Button onClick={() => ctx.saveVd({ insightsEnabled: true })}>Turn on</Button>
            </Row>
          )}
        </Card>
      )}
      <Recent ctx={ctx} />
      {counted && (
        <>
          <Heading>Where you talk</Heading>
          <Apps insights={insights} />
          <Heading right={<span className="text-[13px] text-text-2 tabular-nums">Longest {insights.longestStreak}</span>}>
            {insights.currentStreak} day streak
          </Heading>
          <Streak insights={insights} />
        </>
      )}
    </>
  );
}

/** A canvas drawn once, and again when its size or `deps` change. */
function Drawing({ className, draw, deps }: { className: string; draw: (canvas: HTMLCanvasElement) => void; deps: unknown[] }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current!;
    const resize = new ResizeObserver(() => draw(canvas));
    resize.observe(canvas);
    return () => resize.disconnect();
  }, deps);
  return <canvas ref={ref} aria-hidden="true" className={className} />;
}

function Facts({ facts }: { facts: [value: string, label: string, title?: string][] }) {
  return (
    <dl className="grid border-t border-hairline" style={{ gridTemplateColumns: `repeat(${facts.length}, 1fr)` }}>
      {facts.map(([value, label, title]) => (
        <div key={label} title={title} className="flex flex-col-reverse border-hairline py-3 pr-2 pl-4 first:pl-5 [&+&]:border-l">
          <dt className="text-[13px] text-text-2">{label}</dt>
          <dd className="text-[17px] font-semibold tabular-nums">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Week({ insights: i }: { insights: Insights }) {
  const days = i.heatmap.filter((d) => !d.future).slice(-7);
  const most = Math.max(1, ...days.map((d) => d.words));
  return (
    <Card>
      <div className="flex items-end justify-between gap-4 px-5 pt-5 pb-4">
        <div>
          <p className="font-display text-[44px] leading-none font-semibold tracking-[-0.025em] tabular-nums">{compact(i.weekWords)}</p>
          <p className="mt-2 text-text-2">words this week</p>
        </div>
        <div role="img" aria-label={`Words per day: ${days.map((d) => `${weekday(d.date)} ${d.words}`).join(", ")}`} className="flex gap-[9px] text-center text-[12px] text-text-2">
          {days.map((d, k) => (
            <div key={d.date} title={`${monthDay(d.date)}: ${d.words} words`} className="grid justify-items-center gap-1.5">
              <Drawing className="h-20 w-[26px]" draw={(canvas) => paintColumn(canvas, d.words / most, k === days.length - 1)} deps={[d.words, most]} />
              {weekday(d.date)}
            </div>
          ))}
        </div>
      </div>
      <Facts
        facts={[
          [duration(i.weekSavedSeconds), "typing saved", "This week, compared with typing at 40 words a minute"],
          [`${Math.round(i.wpm)} wpm`, "speaking speed"],
          [compact(i.fillersRemoved), "ums cut"],
          [i.medianLatency == null ? "–" : `${i.medianLatency.toFixed(1)} s`, "to paste", "Middle value of your last 200 dictations"],
        ]}
      />
    </Card>
  );
}

function Apps({ insights: { apps } }: { insights: Insights }) {
  if (apps.length === 0) return <Empty>No dictations this month yet.</Empty>;
  const most = apps[0]!.words;
  return (
    <Card>
      {apps.slice(0, 6).map((app) => (
        <Row key={app.exe} mark={<AppIcon app={app} />} label={<span className="block truncate">{app.name}</span>}>
          <Drawing className="h-2.5 w-[clamp(180px,calc(100vw_-_520px),430px)]" draw={(canvas) => paintShare(canvas, app.words / most)} deps={[app.words, most]} />
          <span className="w-11 text-right text-text-2 tabular-nums lit:text-text">{compact(app.words)}</span>
        </Row>
      ))}
    </Card>
  );
}

function Empty({ children }: { children: ReactNode }) {
  return (
    <Card>
      <p className="px-3.5 py-3 text-text-2">{children}</p>
    </Card>
  );
}

const SHADES = ["bg-fill", "bg-accent/30", "bg-accent/55", "bg-accent/80", "bg-[#8ea8ff]"];

/** The last year, a square per day. A narrow window drops the oldest weeks. */
function Streak({ insights: i }: { insights: Insights }) {
  const most = Math.max(1, ...i.heatmap.map((d) => d.words));
  const shade = (words: number) => SHADES[Math.ceil((words / most) * (SHADES.length - 1))];
  return (
    <Card>
      <div className="px-5 py-4">
        <div className="flex w-fit max-w-[calc(round(down,100%+3px,12px)-3px)] justify-end overflow-hidden">
          <div className="grid shrink-0 auto-cols-[9px] grid-flow-col grid-rows-[repeat(7,9px)] gap-[3px]">
            {i.heatmap.map((d) => (
              <span
                key={d.date}
                title={d.future ? undefined : `${monthDay(d.date)}: ${d.words} words`}
                className={cx("rounded-[2px]", d.future ? "opacity-0" : shade(d.words))}
              />
            ))}
          </div>
        </div>
      </div>
      <Facts
        facts={[
          [compact(i.totalWords), i.since ? `words since ${monthDay(i.since)}` : "words in all"],
          [duration(i.monthSavedSeconds), "saved this month"],
          [compact(i.dictionaryExpansions), "vocabulary fixes"],
        ]}
      />
    </Card>
  );
}
