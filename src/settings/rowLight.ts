// The row under the pointer lights up: its background, its icon and the
// dither. Keyboard focus lights the row it is in, too.
import { useEffect, type RefObject } from "react";
import { setSwell } from "./dither";

export function useRowLight(page: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const root = page.current;
    if (!root) return;
    let lit: HTMLElement | null = null;
    const light = (row: HTMLElement | null, now = false) => {
      if (row === lit) return;
      if (lit) {
        lit.removeAttribute("data-lit");
        setSwell(lit, false, { now });
      }
      lit = row;
      if (!row) return;
      row.setAttribute("data-lit", "");
      setSwell(row, true, { now });
    };
    const rowOf = (target: EventTarget | null) => (target instanceof Element ? target.closest<HTMLElement>("[data-row]") : null);
    const onMove = (e: PointerEvent) => e.pointerType === "mouse" && light(rowOf(e.target));
    const onLeave = () => light(null);
    const onFocus = (e: FocusEvent) => {
      if (e.target instanceof Element && e.target.matches(":focus-visible")) light(rowOf(e.target), true);
    };
    const onBlur = (e: FocusEvent) => {
      if (e.target instanceof Element && e.target.matches(":focus-visible") && !root.contains(e.relatedTarget as Node | null)) light(null, true);
    };
    root.addEventListener("pointermove", onMove);
    root.addEventListener("pointerleave", onLeave);
    root.addEventListener("focusin", onFocus);
    root.addEventListener("focusout", onBlur);
    // Nothing drifts behind another app's window.
    window.addEventListener("blur", onLeave);
    return () => {
      light(null, true);
      root.removeEventListener("pointermove", onMove);
      root.removeEventListener("pointerleave", onLeave);
      root.removeEventListener("focusin", onFocus);
      root.removeEventListener("focusout", onBlur);
      window.removeEventListener("blur", onLeave);
    };
  }, [page]);
}
