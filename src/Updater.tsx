import { useCallback, useEffect, useRef, useState } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { getVersion } from "@tauri-apps/api/app";
import { useT } from "./i18n";
import { Progress } from "./ui";

type State =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "none" }
  | { kind: "available"; update: Update }
  | { kind: "downloading"; update: Update; done: number; total: number | null }
  | { kind: "installing" }
  | { kind: "error"; message: string };

/** Sprawdzanie aktualizacji; `auto` = ustawienie „Sprawdzaj przy uruchomieniu”. */
export function useUpdater(auto: boolean | null) {
  const t = useT();
  const [state, setState] = useState<State>({ kind: "idle" });
  const [version, setVersion] = useState("");
  const autoDone = useRef(false);

  const runCheck = useCallback(async (silent: boolean) => {
    if (!silent) setState({ kind: "checking" });
    try {
      const update = await check();
      if (update) setState({ kind: "available", update });
      else setState(silent ? { kind: "idle" } : { kind: "none" });
    } catch (e) {
      // przy automatycznym sprawdzaniu (np. brak internetu) nie przeszkadzamy
      setState(silent ? { kind: "idle" } : { kind: "error", message: String(e) });
    }
  }, []);

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  // ustawienia wczytują się asynchronicznie; sprawdzamy raz, gdy już je znamy
  useEffect(() => {
    if (auto === null || autoDone.current) return;
    autoDone.current = true;
    if (auto) runCheck(true);
  }, [auto, runCheck]);

  const install = async (update: Update) => {
    let done = 0;
    let total: number | null = null;
    try {
      await update.downloadAndInstall((ev) => {
        if (ev.event === "Started") total = ev.data.contentLength ?? null;
        else if (ev.event === "Progress") done += ev.data.chunkLength;
        else if (ev.event === "Finished") {
          setState({ kind: "installing" });
          return;
        }
        setState({ kind: "downloading", update, done, total });
      });
      await relaunch();
    } catch (e) {
      setState({ kind: "error", message: String(e) });
    }
  };

  const dismiss = () => setState({ kind: "idle" });
  let banner: React.ReactNode = null;
  if (state.kind === "available") {
    banner = (
      <div className="update-banner">
        <div className="grow">
          <strong>{t.updater.available(state.update.version)}</strong>
          <span className="meta"> {t.updater.youHave(version)}</span>
          {state.update.body && <p className="meta notes">{state.update.body}</p>}
        </div>
        <button className="btn small" onClick={dismiss}>
          {t.updater.later}
        </button>
        <button className="btn small primary" onClick={() => install(state.update)}>
          {t.updater.install}
        </button>
      </div>
    );
  } else if (state.kind === "downloading") {
    const pct = state.total ? state.done / state.total : null;
    banner = (
      <div className="update-banner">
        <div className="grow">
          <strong>{t.updater.downloading(state.update.version)}</strong>
          <span className="meta"> {pct != null ? `${Math.round(pct * 100)}%` : `${Math.round(state.done / 1048576)} MB`}</span>
          <Progress value={pct} running />
        </div>
      </div>
    );
  } else if (state.kind === "installing") {
    banner = (
      <div className="update-banner">
        <strong>{t.updater.installing}</strong>
      </div>
    );
  } else if (state.kind === "none") {
    banner = (
      <div className="update-banner">
        <span className="grow">{t.updater.latest(version)}</span>
        <button className="btn small" onClick={dismiss}>
          OK
        </button>
      </div>
    );
  } else if (state.kind === "error") {
    banner = (
      <div className="update-banner error-banner">
        <span className="grow">{t.updater.failed(state.message)}</span>
        <button className="btn small" onClick={dismiss}>
          OK
        </button>
      </div>
    );
  }

  const busy = state.kind === "checking" || state.kind === "downloading" || state.kind === "installing";
  return { version, banner, busy, checking: state.kind === "checking", check: () => runCheck(false) };
}

export type UpdaterApi = ReturnType<typeof useUpdater>;
