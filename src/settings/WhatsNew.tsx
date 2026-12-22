// What's new, shown once after an update. Rewrite SINCE and ITEMS for each
// release worth telling people about, and set NEWS in src-tauri/src/updates.rs.
import { useEffect, useRef, type ReactNode } from "react";
import { BookOpenText, Browser, ClipboardText, Lightning, MicrophoneSlash, type Icon } from "@phosphor-icons/react";
import { api } from "../lib/api";
import type { Ctx } from "./App";
import { breatheLogo } from "./dither";
import { Button, Sheet, Switch } from "./ui";

const SINCE = "0.3.2";

const ITEMS: { icon: Icon; title: string; detail: string; Control?: (props: { ctx: Ctx; label: string }) => ReactNode }[] = [
  { icon: Lightning, title: "Twice as fast", detail: "Your text is ready in about half the time." },
  { icon: Browser, title: "New Settings", detail: "Five pages, black glass, and search with Ctrl K." },
  {
    icon: MicrophoneSlash,
    title: "Mute me in calls",
    detail: "Set Discord's Push to Mute key to F13.",
    Control: ({ ctx, label }) => (
      <Switch label={label} checked={ctx.state.settings.voiceDictation.muteKey} onChange={(muteKey) => ctx.saveVd({ muteKey })} />
    ),
  },
  { icon: ClipboardText, title: "Only the right window", detail: "If another window jumps in front, your text waits on the clipboard." },
  { icon: BookOpenText, title: "Words that sound alike", detail: "Vocabulary turns “graphina” into Grafana." },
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
      <ul className="-mx-5 divide-y divide-hairline">
        {ITEMS.map(({ icon: ItemIcon, title, detail, Control }) => (
          <li key={title} className="flex items-center gap-[13px] px-5 py-2.5">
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
