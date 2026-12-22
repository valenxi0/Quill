// The building blocks of the Settings window.
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { CaretDown, Check, Copy, Trash, Warning as WarningIcon, type Icon } from "@phosphor-icons/react";

export function cx(...parts: (string | false | null | undefined)[]): string {
  return parts.filter(Boolean).join(" ");
}

export function Card({ children, className, ...rest }: { children: ReactNode; className?: string; role?: string; "aria-label"?: string }) {
  return (
    <section className={cx("overflow-hidden rounded-[9px] border border-hairline bg-card", className)} {...rest}>
      {children}
    </section>
  );
}

/** The quiet title above a card. */
export function Heading({ children, right }: { children: ReactNode; right?: ReactNode }) {
  return (
    <div className="mt-2 -mb-1.5 flex min-h-[22px] items-center justify-between gap-3 px-3.5 first:mt-0">
      <h2 className="text-[14px] text-text-2">{children}</h2>
      {right}
    </div>
  );
}

export const ROW = "group/row relative isolate flex min-h-[46px] w-full items-center gap-[13px] overflow-hidden border-hairline px-3.5 py-[7px] text-left transition-[background-color] duration-[120ms] data-lit:bg-lit [&+&]:border-t";
const ROW_ICON = "flex w-[18px] shrink-0 justify-center text-text-2 transition-[color] duration-[120ms] group-data-lit/row:text-glow";

export interface RowProps {
  icon?: Icon;
  /** In place of `icon`, such as an app's own. */
  mark?: ReactNode;
  label: ReactNode;
  /** One line, only where the label isn't enough. */
  detail?: ReactNode;
  /** Something that needs attention. */
  warning?: ReactNode;
  /** The control. */
  children?: ReactNode;
}

function RowText({ label, detail, warning }: RowProps) {
  return (
    <span className="min-w-0 flex-1 font-medium">
      {label}
      {detail && <span className="mt-px block text-[13px] font-normal text-pretty text-text-2">{detail}</span>}
      {warning && <Warning>{warning}</Warning>}
    </span>
  );
}

function RowIcon({ icon: RowGlyph, mark }: RowProps) {
  return <span className={ROW_ICON}>{mark ?? (RowGlyph && <RowGlyph size={18} />)}</span>;
}

const isControl = (target: EventTarget) => target instanceof Element && target.closest("button, a, input, select, textarea") !== null;

/** One line of a card. `data-row` is what the dither lights (see `rowLight.ts`). */
export function Row({ onClick, ...props }: RowProps & { onClick?: () => void }) {
  const click = onClick && ((e: MouseEvent) => !isControl(e.target) && onClick());
  return (
    <div data-row className={ROW} onClick={click}>
      <RowIcon {...props} />
      <RowText {...props} />
      {props.children && <span className="flex shrink-0 items-center gap-2.5">{props.children}</span>}
    </div>
  );
}

/** A row that is itself a button. */
export function RowButton({ children, className, tabIndex, ...rest }: {
  children: ReactNode;
  className?: string;
  onClick: () => void;
  tabIndex?: number;
  role?: string;
  "aria-checked"?: boolean;
  "aria-expanded"?: boolean;
  "aria-controls"?: string;
}) {
  return (
    <button type="button" data-row tabIndex={tabIndex} className={cx(ROW, "outline-offset-[-2px]", className)} {...rest}>
      {children}
    </button>
  );
}
RowButton.Icon = RowIcon;
RowButton.Text = RowText;

/** A row with a switch; clicking anywhere on it flips the switch. */
export function ToggleRow({ checked, onChange, disabled, children, ...row }: RowProps & {
  label: string;
  checked: boolean;
  onChange: (on: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <Row {...row} onClick={disabled ? undefined : () => onChange(!checked)}>
      {children}
      <Switch label={row.label} checked={checked} disabled={disabled} onChange={onChange} />
    </Row>
  );
}

export function Switch({ checked, onChange, disabled, label }: {
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  label: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cx(
        "relative h-[22px] w-[38px] shrink-0 rounded-full shadow-[inset_0_0_0_1px_rgb(255_255_255/0.2)] transition-[background-color] duration-150 disabled:opacity-40",
        checked ? "bg-accent" : "bg-[rgb(255_255_255/0.2)]",
      )}
    >
      <span
        className={cx(
          "absolute top-[3px] left-[3px] h-4 w-4 rounded-full bg-white transition-[translate] duration-150 ease-out-strong",
          checked && "translate-x-4",
        )}
      />
    </button>
  );
}

/** A choice from a short list, drawn as its current value. */
export function Picker<T extends string>({ label, value, options, onChange, disabled }: {
  label: string;
  value: T;
  options: readonly { value: T; label: string }[];
  onChange: (v: T) => void;
  disabled?: boolean;
}) {
  return (
    <span className="relative flex shrink-0 items-center">
      <select
        aria-label={label}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value as T)}
        className="-mr-1.5 h-[30px] max-w-[230px] appearance-none truncate rounded-[6px] pr-6 pl-2 font-medium [field-sizing:content] [text-align-last:right] hover:bg-fill disabled:opacity-50"
      >
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
      <CaretDown size={13} className="pointer-events-none absolute right-0 text-text-2 lit:text-text" />
    </span>
  );
}

/** Arrow keys for a radio group: pick the next value and move focus to it. */
export function radioKeys<T>(values: readonly T[], value: T, pick: (v: T) => void) {
  return (e: KeyboardEvent<HTMLElement>) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const next = (Math.max(0, values.indexOf(value)) + step + values.length) % values.length;
    pick(values[next]!);
    e.currentTarget.querySelectorAll<HTMLElement>("[role=radio]")[next]?.focus();
  };
}

export function Segmented<T extends string>({ label, value, options, onChange, disabled }: {
  label: string;
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
  disabled?: boolean;
}) {
  const index = Math.max(0, options.findIndex((o) => o.value === value));
  return (
    <div
      className={cx("relative flex rounded-[8px] bg-fill p-[3px]", disabled && "pointer-events-none opacity-50")}
      role="radiogroup"
      aria-label={label}
      onKeyDown={radioKeys(options.map((o) => o.value), value, onChange)}
    >
      <span
        className="absolute top-[3px] bottom-[3px] rounded-[6px] bg-fill-strong shadow-edge transition-[left] duration-200 ease-out-strong"
        style={{ left: `calc(${(index / options.length) * 100}% + 3px)`, width: `calc(${100 / options.length}% - 6px)` }}
      />
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          disabled={disabled}
          aria-checked={o.value === value}
          tabIndex={o.value === value ? 0 : -1}
          onClick={() => onChange(o.value)}
          className={cx("relative z-10 flex-1 rounded-[6px] px-2 py-[5px] text-[13px]", o.value === value ? "font-medium" : "text-text-2")}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

type ButtonKind = "default" | "primary" | "destructive" | "plain";

export function Button({ children, onClick, kind = "default", disabled, title, type = "button" }: {
  children: ReactNode;
  onClick?: () => void;
  kind?: ButtonKind;
  disabled?: boolean;
  title?: string;
  type?: "button" | "submit";
}) {
  return (
    <button
      type={type}
      onClick={onClick}
      disabled={disabled}
      title={title}
      className={cx(
        "inline-flex h-[30px] shrink-0 items-center justify-center gap-1.5 rounded-[7px] px-3 font-medium whitespace-nowrap transition-[background-color,scale] duration-100 active:scale-[0.96] disabled:opacity-40 disabled:active:scale-100",
        kind === "default" && "bg-fill shadow-edge hover:bg-fill-strong",
        kind === "primary" && "bg-text text-[#111] hover:bg-white",
        kind === "destructive" && "bg-fill text-[#ff8a82] shadow-edge hover:bg-fill-strong",
        kind === "plain" && "text-text-2 hover:bg-fill hover:text-text lit:text-text",
      )}
    >
      {children}
    </button>
  );
}

export function IconButton({ onClick, label, icon: Glyph, expanded }: { onClick: () => void; label: string; icon: Icon; expanded?: boolean }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      aria-expanded={expanded}
      title={label}
      className="inline-flex h-[30px] w-[30px] shrink-0 items-center justify-center rounded-[7px] text-text-2 hover:bg-fill hover:text-text lit:text-text"
    >
      <Glyph size={17} />
    </button>
  );
}

export function CopyButton({ text, label = "Copy", onCopy }: { text: string; label?: string; onCopy: (text: string) => void }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1200);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <IconButton
      label={copied ? "Copied" : label}
      icon={copied ? Check : Copy}
      onClick={() => {
        onCopy(text);
        setCopied(true);
      }}
    />
  );
}

export function TrashButton({ label, onClick }: { label: string; onClick: () => void }) {
  return <IconButton label={label} icon={Trash} onClick={onClick} />;
}

/** A shortcut's keys, "Ctrl+Alt+M" as three caps. */
export function Keys({ keys }: { keys: string }) {
  return keys.split("+").map((key) => (
    <kbd key={key} className="grid h-7 min-w-7 place-items-center rounded-[7px] bg-fill px-2 font-sans text-[13px] font-medium shadow-edge">
      {key}
    </kbd>
  ));
}

export function Capsule({ children }: { children: ReactNode }) {
  return <span className="inline-flex shrink-0 items-center rounded-full bg-fill px-2 py-px text-[12px] text-text-2 lit:text-text">{children}</span>;
}

export function Spinner() {
  return <span className="inline-block h-3.5 w-3.5 shrink-0 rounded-full border-2 border-fill-strong border-t-glow" style={{ animation: "spin 0.8s linear infinite" }} />;
}

export function Progress({ fraction, label }: { fraction: number; label: string }) {
  return (
    <span
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.floor(fraction * 100)}
      className="mt-1.5 mb-1 block h-[4px] w-full overflow-hidden rounded-full bg-fill-strong"
    >
      <span className="block h-full rounded-full bg-accent transition-[width] duration-200" style={{ width: `${fraction * 100}%` }} />
    </span>
  );
}

export function Warning({ children }: { children: ReactNode }) {
  return (
    <span role="status" className="mt-1 flex items-start gap-1.5 text-[13px] font-normal text-alert">
      <WarningIcon size={15} className="mt-[1.5px] shrink-0" />
      <span className="min-w-0 text-pretty">{children}</span>
    </span>
  );
}

/** A dialog over the window. */
export function Sheet({ title, header, children, onClose, footer, width = 460 }: {
  title: string;
  /** Instead of the plain title. */
  header?: ReactNode;
  children: ReactNode;
  onClose: () => void;
  footer: ReactNode;
  width?: number;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    const before = document.activeElement;
    const sheet = ref.current!;
    (sheet.querySelector<HTMLElement>("input, textarea") ?? sheet).focus();
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape") close.current();
      if (e.key !== "Tab") return;
      // Tab stays inside the dialog.
      const stops = [...sheet.querySelectorAll<HTMLElement>("button, input, select, textarea")].filter((s) => s.tabIndex >= 0 && !s.matches(":disabled"));
      const [first, last] = [stops[0], stops.at(-1)];
      const leaving = e.shiftKey ? document.activeElement === first || document.activeElement === sheet : document.activeElement === last;
      if (!leaving) return;
      e.preventDefault();
      (e.shiftKey ? last : first)?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      if (before instanceof HTMLElement) before.focus({ preventScroll: true });
    };
  }, []);
  return createPortal(
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-6" onMouseDown={onClose}>
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        className="relative flex max-h-full flex-col rounded-[14px] bg-sheet shadow-[0_18px_50px_rgb(0_0_0/0.6),inset_0_0_0_1px_var(--edge)] outline-none"
        style={{ width, animation: "pop-in 0.16s ease-out" }}
        onMouseDown={(e) => e.stopPropagation()}
      >
        {header ?? <h2 className="px-5 pt-4 pb-3 text-[16px] font-semibold">{title}</h2>}
        <div className="min-h-0 flex-1 overflow-y-auto px-5 pb-1">{children}</div>
        <div className="flex items-center justify-end gap-2 px-5 pt-3 pb-4">{footer}</div>
      </div>
    </div>,
    document.body,
  );
}

const FIELD = "selectable rounded-[7px] border border-[#57575c] bg-well px-2.5 placeholder:text-text-2 focus:border-glow focus:outline-none";

/** A one-line field inside a row. */
export function RowField({ label, value, onChange, autoFocus }: { label: string; value: string; onChange: (v: string) => void; autoFocus?: boolean }) {
  return (
    <input aria-label={label} placeholder={label} value={value} autoFocus={autoFocus} onChange={(e) => onChange(e.target.value)} className={cx(FIELD, "h-[30px] w-0 min-w-0 flex-1")} />
  );
}

export function TextField({ label, value, onChange, placeholder, multiline, mono }: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  multiline?: boolean;
  mono?: boolean;
}) {
  const field = {
    value,
    placeholder,
    onChange: (e: { target: { value: string } }) => onChange(e.target.value),
    className: cx(FIELD, "w-full py-1.5", mono && "font-mono text-[13px]", multiline && "min-h-[90px] resize-y"),
  };
  return (
    <label className="mb-3 block">
      <span className="mb-1 block text-[13px] text-text-2">{label}</span>
      {multiline ? <textarea {...field} /> : <input {...field} />}
    </label>
  );
}

/** A slider that saves when you let go. */
export function Slider({ label, value, min, max, step, onCommit }: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  onCommit: (v: number) => void;
}) {
  const [shown, setShown] = useState(value);
  useEffect(() => setShown(value), [value]);
  const commit = () => shown !== value && onCommit(shown);
  return (
    <>
      <input
        type="range"
        aria-label={label}
        aria-valuetext={`${shown}%`}
        min={min}
        max={max}
        step={step}
        value={shown}
        onChange={(e) => setShown(Number(e.target.value))}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
        className="w-[130px]"
        style={{ "--filled": `${((shown - min) / (max - min)) * 100}%` } as CSSProperties}
      />
      <span className="w-9 text-right tabular-nums">{shown}%</span>
    </>
  );
}

/** Run a command and keep its error message, if it fails. */
export function useAttempt(): [string | null, (work: Promise<unknown>) => void] {
  const [error, setError] = useState<string | null>(null);
  return [
    error,
    (work) => {
      setError(null);
      work.catch((e) => setError(String(e)));
    },
  ];
}
