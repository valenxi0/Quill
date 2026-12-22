// Quill draws its own title bar, so the glass runs to the top of the window.
import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import appIcon from "../../src-tauri/icons/32x32.png";
import { cx } from "./ui";

/** Windows' own caption glyphs. */
const GLYPHS = "\"Segoe Fluent Icons\", \"Segoe MDL2 Assets\"";
const MINIMIZE = "\uE921";
const MAXIMIZE = "\uE922";
const RESTORE = "\uE923";
const CLOSE = "\uE8BB";

export function useMaximized() {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const window = getCurrentWindow();
    const check = () => window.isMaximized().then((on) => setMaximized(on === true));
    check();
    const listening = window.onResized(check);
    return () => {
      listening.then((stop) => stop());
    };
  }, []);
  return maximized;
}

function CaptionButton({ label, glyph, onClick, close }: { label: string; glyph: string; onClick: () => void; close?: boolean }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      style={{ fontFamily: GLYPHS }}
      className={cx("grid h-9 w-[46px] place-items-center text-[10px] outline-offset-[-3px]", close ? "hover:bg-[#c42b1c]" : "hover:bg-fill")}
    >
      {glyph}
    </button>
  );
}

export function TitleBar({ maximized }: { maximized: boolean }) {
  return (
    <header data-tauri-drag-region="deep" className="flex h-9 shrink-0 items-center gap-[9px] pl-3.5 text-[12.5px]">
      <img src={appIcon} alt="" className="h-4 w-4" />
      <span className="flex-1">Quill</span>
      <CaptionButton label="Minimize" glyph={MINIMIZE} onClick={() => getCurrentWindow().minimize()} />
      <CaptionButton label={maximized ? "Restore" : "Maximize"} glyph={maximized ? RESTORE : MAXIMIZE} onClick={() => getCurrentWindow().toggleMaximize()} />
      <CaptionButton label="Close" glyph={CLOSE} close onClick={() => getCurrentWindow().close()} />
    </header>
  );
}
