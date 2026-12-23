// What's new, shown once after an update. Rewrite SINCE and ITEMS for each
// release worth telling people about, and set NEWS in src-tauri/src/updates.rs.
import { useEffect, useRef, type ReactNode } from "react";
import { Browser, MicrophoneSlash, type Icon } from "@phosphor-icons/react";
import { api } from "../lib/api";
import type { Ctx } from "./App";
import { breatheLogo, raceBars } from "./dither";
import { Button, cx, Sheet, Switch } from "./ui";

const SINCE = "0.3.2";

/** Seconds from letting go of the key to the text, before pasting: the median of
 * 30 recordings on a Ryzen 7 7800X3D with an RTX 3070 Ti. */
const WAITS = [
  { version: SINCE, seconds: 0.5 },
  { version: "0.4", seconds: 0.26 },
];

const ITEMS: { icon: Icon; title: string; detail: string; Control?: (props: { ctx: Ctx; label: string }) => ReactNode }[] = [
  { icon: Browser, title: "New Settings", detail: "Five pages, black glass, and search with Ctrl K." },
  {
    icon: MicrophoneSlash,
    title: "Mute me in calls",
    detail: "Set Discord's Push to Mute key to F13.",
    Control: ({ ctx, label }) => (
      <Switch label={label} checked={ctx.state.settings.voiceDictation.muteKey} onChange={(muteKey) => ctx.saveVd({ muteKey })} />
    ),
  },
];

export function WhatsNew({ ctx, onClose }: { ctx: Ctx; onClose: () => void }) {
  return (
    <Sheet
      title="What's new"
      header={<Header version={ctx.state.news} />}
      onClose={onClose}
      footer={
        <>
          <Button kind="plain" onClick={() => api.openReleases()}>
            All changes
          </Button>
          <Button kind="primary" onClick={onClose}>
            Got it
          </Button>
        </>
      }
    >
      <Speed />
      <ul className="-mx-5 divide-y divide-hairline border-y border-hairline">
        {ITEMS.map(({ icon: ItemIcon, title, detail, Control }) => (
          <li key={title} className="flex items-center gap-[13px] px-5 py-3">
            <ItemIcon size={18} className="shrink-0 text-glow" />
            <div className="min-w-0 flex-1">
              <p className="font-medium">{title}</p>
              <p className="text-[13px] text-text-2">{detail}</p>
            </div>
            {Control && <Control ctx={ctx} label={title} />}
          </li>
        ))}
      </ul>
    </Sheet>
  );
}

function Speed() {
  const bars = useRef<HTMLDivElement>(null);
  useEffect(() => raceBars([...bars.current!.querySelectorAll("canvas")], WAITS.map((w) => w.seconds)), []);
  return (
    <section className="pt-[18px] pb-5">
      <h3 className="font-display text-[17px] leading-[1.3] font-semibold">Twice as fast</h3>
      <p className="text-[13px] text-text-2">From letting go of the key to your text.</p>
      <div ref={bars} className="mt-3.5 flex flex-col gap-2 text-[13px]">
        {WAITS.map(({ version, seconds }, i) => (
          <div key={version} className={cx("flex items-center gap-3", i === WAITS.length - 1 ? "font-semibold" : "text-text-2")}>
            <span className="w-[34px]">{version}</span>
            <canvas aria-hidden="true" className="h-3.5 w-[300px]" />
            <span className="ml-auto tabular-nums">{seconds.toFixed(2)} s</span>
          </div>
        ))}
      </div>
    </section>
  );
}

function Header({ version }: { version: string }) {
  const logo = useRef<HTMLCanvasElement>(null);
  useEffect(() => breatheLogo(logo.current!), []);
  return (
    <header className="flex h-[136px] shrink-0 items-center overflow-hidden rounded-t-[14px] border-b border-hairline pl-5">
      <div className="flex-1">
        <h2 className="font-display text-[24px] leading-[1.2] font-semibold">Quill {version}</h2>
        <p className="mt-0.5 text-[13px] text-text-2">What's new since {SINCE}</p>
      </div>
      <canvas ref={logo} aria-hidden="true" className="h-[136px] w-[190px]" />
    </header>
  );
}
