import { ArrowCounterClockwise, X } from "@phosphor-icons/react";
import { api, type ShortcutSlot, type UiState } from "../lib/api";
import type { Ctx } from "./App";
import { Button, IconButton, Keys } from "./ui";

export const CAPTURE_HINT =
  "Hold Ctrl, Alt, Shift or Win, then press another key. A mouse side button, or Right Ctrl or Right Alt tapped alone, also works. Esc cancels.";

export function shortcutState(s: UiState, slot: ShortcutSlot) {
  return {
    dictate: { capturing: s.capturingHotkey, keys: s.hotkeyDisplay, isDefault: s.hotkeyIsDefault },
    raw: { capturing: s.capturingRawHotkey, keys: s.rawHotkeyDisplay, isDefault: s.rawHotkeyDisplay === null },
    sketch: { capturing: s.capturingSketchHotkey, keys: s.sketchHotkeyDisplay, isDefault: s.sketchHotkeyIsDefault },
  }[slot];
}

/** A shortcut's keys; click them to press new ones. */
export function ShortcutKeys({ ctx, slot = "dictate" }: { ctx: Ctx; slot?: ShortcutSlot }) {
  const { capturing, keys, isDefault } = shortcutState(ctx.state, slot);
  if (capturing) {
    return (
      <Button kind="primary" onClick={() => api.cancelHotkeyCapture()}>
        Press keys, or Esc
      </Button>
    );
  }
  const begin = () => api.beginHotkeyCapture(slot);
  if (keys === null) return <Button onClick={begin}>Set</Button>;
  return (
    <>
      {!isDefault && (
        <IconButton
          label={slot === "raw" ? "Clear shortcut" : "Back to the default shortcut"}
          icon={slot === "raw" ? X : ArrowCounterClockwise}
          onClick={() => api.resetHotkey(slot)}
        />
      )}
      <button type="button" aria-label={`Shortcut ${keys}. Change it`} title="Change shortcut" onClick={begin} className="flex gap-1 rounded-[7px]">
        <Keys keys={keys} />
      </button>
    </>
  );
}
