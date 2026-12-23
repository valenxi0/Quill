// The speech model: picking one, downloading it, and what to do when it
// needs attention.
import { useEffect, useState, type ReactNode } from "react";
import { Cpu, DownloadSimple, SlidersHorizontal } from "@phosphor-icons/react";
import { api, type AssetView, type EngineView } from "../lib/api";
import { bytes } from "../lib/format";
import type { Ctx } from "./App";
import { Button, Capsule, Card, cx, IconButton, Picker, Progress, Row, Sheet, Spinner, useAttempt, Warning } from "./ui";

export const totalSize = (assets: AssetView[]) => assets.reduce((n, a) => n + a.size, 0);
export const downloadedSize = (assets: AssetView[]) =>
  assets.reduce((n, a) => n + (a.state.state === "downloaded" ? a.size : a.state.state === "downloading" ? a.state.bytes : 0), 0);
const missing = (e: EngineView) => e.assets.filter((a) => a.state.state !== "downloaded");
export const failure = (e: EngineView) => e.assets.flatMap((a) => (a.state.state === "failed" ? [a.state.message] : []))[0];

export const selectedEngine = (ctx: Ctx) => ctx.state.engines.find((e) => e.id === ctx.state.settings.voiceDictation.engine);

/** Where a model that isn't ready stands. */
function downloadLine(e: EngineView) {
  if (!e.supported) return "Not in this build.";
  if (e.assets.some((a) => a.state.state === "verifying")) return "Checking the download…";
  if (e.busy) return `Downloading ${bytes(downloadedSize(e.assets))} of ${bytes(totalSize(e.assets))}`;
  if (e.updateAvailable) return "A newer version is available.";
  return `Needs a ${bytes(totalSize(missing(e)))} download.`;
}

/** Download, retry, update or cancel, whichever fits. Asks first, with the licenses. */
function DownloadButton({ engine: e, run }: { engine: EngineView; run: (work: Promise<unknown>) => void }) {
  const [asking, setAsking] = useState(false);
  if (!e.supported) return null;
  if (e.busy) return <Button onClick={() => run(api.cancelDownload(e.id))}>Cancel</Button>;
  if (e.ready && !e.updateAvailable) return null;
  return (
    <>
      <Button kind="primary" onClick={() => setAsking(true)}>
        {e.updateAvailable ? "Update" : failure(e) ? "Retry" : "Download"}
      </Button>
      {asking && (
        <Sheet
          title={`Download ${e.title}`}
          onClose={() => setAsking(false)}
          footer={
            <>
              <Button onClick={() => setAsking(false)}>Cancel</Button>
              <Button
                kind="primary"
                onClick={() => {
                  setAsking(false);
                  run(api.downloadEngine(e.id));
                }}
              >
                Download {bytes(totalSize(missing(e)))}
              </Button>
            </>
          }
        >
          <p className="mb-3 text-text-2">The files come from Hugging Face, and Quill checks them against known checksums.</p>
          {missing(e).map((a) => (
            <div key={a.id} className="mb-2 rounded-[8px] bg-fill px-3 py-2">
              <div className="flex items-center gap-2">
                <span className="font-medium">{a.title}</span>
                <span className="text-[13px] text-text-2">{bytes(a.size)}</span>
                <span className="ml-auto">
                  <Capsule>{a.license}</Capsule>
                </span>
              </div>
              <p className="mt-1 text-[13px] text-text-2">{a.licenseNote}</p>
            </div>
          ))}
        </Sheet>
      )}
    </>
  );
}

/** A download that is needed, running or failed. */
export function DownloadRow({ engine: e }: { engine: EngineView }) {
  const [error, run] = useAttempt();
  return (
    <Row
      icon={DownloadSimple}
      label={e.title}
      detail={
        <>
          {downloadLine(e)}
          {e.busy && <Progress label={`Downloading ${e.title}`} fraction={downloadedSize(e.assets) / totalSize(e.assets)} />}
        </>
      }
      warning={error ?? (e.busy ? undefined : failure(e))}
    >
      <DownloadButton engine={e} run={run} />
    </Row>
  );
}

export function SpeechModelRow({ ctx, label }: { ctx: Ctx; label: string }) {
  const [managing, setManaging] = useState(false);
  const engine = selectedEngine(ctx);
  const offered = ctx.state.engines.filter((e) => e.supported || e === engine);
  return (
    <>
      <Row icon={Cpu} label={label} detail={engine && !engine.ready ? downloadLine(engine) : undefined}>
        <IconButton label="Manage speech models" icon={SlidersHorizontal} onClick={() => setManaging(true)} />
        <Picker
          label={label}
          value={ctx.state.settings.voiceDictation.engine}
          options={offered.map((e) => ({ value: e.id, label: e.title }))}
          onChange={(engine) => ctx.saveVd({ engine })}
        />
      </Row>
      {managing && <ModelsSheet ctx={ctx} onClose={() => setManaging(false)} />}
    </>
  );
}

/** Every model: what it is good at, its files, and downloading or removing it. */
function ModelsSheet({ ctx, onClose }: { ctx: Ctx; onClose: () => void }) {
  return (
    <Sheet
      title="Speech models"
      width={620}
      onClose={onClose}
      footer={
        <>
          <span className="mr-auto text-[13px] text-text-2">
            <Loaded ctx={ctx} />
          </span>
          <Button onClick={onClose}>Done</Button>
        </>
      }
    >
      <div role="radiogroup" aria-label="Speech model" className="flex flex-col">
        {ctx.state.engines.map((e) => (
          <Model key={e.id} engine={e} selected={e === selectedEngine(ctx)} onSelect={() => ctx.saveVd({ engine: e.id })} />
        ))}
      </div>
    </Sheet>
  );
}

function Loaded({ ctx }: { ctx: Ctx }) {
  const { status } = ctx.state;
  if (status.engineLoading) {
    return (
      <span className="flex items-center gap-2">
        <Spinner /> Loading. The first time takes longest.
      </span>
    );
  }
  if (status.kind !== "ready") return null;
  if (status.engineLoaded) return "Loaded and ready.";
  return <Button onClick={() => api.loadEngine()}>Load now</Button>;
}

function fileLine(a: AssetView): ReactNode {
  switch (a.state.state) {
    case "downloading":
      return `Downloading ${bytes(a.state.bytes)} of ${bytes(a.state.total)}`;
    case "verifying":
      return "Checking the download…";
    case "downloaded":
      return `${bytes(a.size)}, ${a.license}, runs on ${a.runtime}`;
    case "failed":
      return <span className="text-alert">{a.state.message}</span>;
    case "updateAvailable":
      return "A newer version is available.";
    case "notDownloaded":
      return `${bytes(a.size)}, ${a.license}`;
  }
}

function Model({ engine: e, selected, onSelect }: { engine: EngineView; selected: boolean; onSelect: () => void }) {
  const [error, run] = useAttempt();
  return (
    <div className="border-hairline py-3 [&+&]:border-t">
      <div className="flex items-start gap-3">
        <button
          type="button"
          role="radio"
          aria-checked={selected}
          aria-label={e.title}
          disabled={!e.supported}
          onClick={onSelect}
          className={cx("mt-[2px] grid h-[17px] w-[17px] shrink-0 place-items-center rounded-full border", selected ? "border-accent bg-accent" : "border-[#77777d]")}
        >
          {selected && <span className="h-[6px] w-[6px] rounded-full bg-white" />}
        </button>
        <div className="min-w-0 flex-1" onClick={e.supported ? onSelect : undefined}>
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{e.title}</span>
            <Capsule>{e.badge}</Capsule>
          </div>
          <p className="mt-0.5 text-[13px] text-text-2">{e.summary}</p>
          <p className="mt-0.5 text-[13px] text-text-2">{e.languageNote}</p>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {e.hasData && !e.busy && (
            <Button kind="destructive" onClick={() => run(api.removeEngine(e.id))}>
              Remove
            </Button>
          )}
          {e.supported ? <DownloadButton engine={e} run={run} /> : <span className="text-[13px] text-text-2">Not in this build</span>}
        </div>
      </div>
      <div className="mt-1.5 ml-[29px] flex flex-col gap-1.5 text-[13px]">
        {e.assets.map((a) => (
          <div key={a.id} className="flex items-center gap-2">
            <div className="min-w-0 flex-1">
              <span>{a.title}</span> <span className="text-text-2">{fileLine(a)}</span>
              {a.state.state === "downloading" && <Progress label={`Downloading ${a.title}`} fraction={a.state.fraction} />}
            </div>
            {a.state.state === "failed" && e.assets.length > 1 && <Button onClick={() => run(api.downloadAsset(a.id))}>Retry</Button>}
          </div>
        ))}
        {error && <Warning>{error}</Warning>}
      </div>
    </div>
  );
}

/** The graphics driver crashed on the last start, so Quill is on the CPU. */
export function GpuNotice() {
  const [crashed, setCrashed] = useState(false);
  const [error, run] = useAttempt();
  useEffect(() => {
    api.gpuFallback().then(setCrashed).catch(() => {});
  }, []);
  if (!crashed) return null;
  return (
    <Card>
      <Row icon={Cpu} label="Quill is using the CPU" detail="The graphics driver crashed while starting. Trying again restarts Quill." warning={error}>
        <Button onClick={() => run(api.retryGpu())}>Try the GPU again</Button>
      </Row>
    </Card>
  );
}
