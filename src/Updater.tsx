import { useCallback, useEffect, useState } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { getVersion } from "@tauri-apps/api/app";

type State =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "none" }
  | { kind: "available"; update: Update }
  | { kind: "downloading"; update: Update; done: number; total: number | null }
  | { kind: "installing" }
  | { kind: "error"; message: string };

const AUTO_KEY = "konvert.autoUpdateCheck";

function readAuto(): boolean {
  try {
    return localStorage.getItem(AUTO_KEY) !== "0";
  } catch {
    return true;
  }
}

/** Przycisk „Aktualizacje” w nagłówku i baner, gdy jest nowa wersja. */
export function useUpdater() {
  const [state, setState] = useState<State>({ kind: "idle" });
  const [version, setVersion] = useState("");
  const [auto, setAuto] = useState(readAuto);

  const toggleAuto = (v: boolean) => {
    setAuto(v);
    try {
      localStorage.setItem(AUTO_KEY, v ? "1" : "0");
    } catch {
      /* brak dostępu do pamięci – ustawienie tylko na tę sesję */
    }
  };

  const autoToggle = (
    <label className="auto-toggle">
      <input type="checkbox" checked={auto} onChange={(e) => toggleAuto(e.target.checked)} />
      Sprawdzaj przy uruchomieniu
    </label>
  );

  const runCheck = useCallback(async (silent: boolean) => {
    if (!silent) setState({ kind: "checking" });
    try {
      const update = await check();
      if (update) setState({ kind: "available", update });
      else setState(silent ? { kind: "idle" } : { kind: "none" });
    } catch (e) {
      // Przy automatycznym sprawdzaniu (np. brak internetu) nie przeszkadzamy.
      setState(silent ? { kind: "idle" } : { kind: "error", message: String(e) });
    }
  }, []);

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
    if (readAuto()) runCheck(true);
  }, [runCheck]);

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

  const button = (
    <button
      className="ghost"
      onClick={() => runCheck(false)}
      disabled={state.kind === "checking" || state.kind === "downloading" || state.kind === "installing"}
      title={version ? `Zainstalowana wersja ${version}` : undefined}
    >
      {state.kind === "checking" ? "Sprawdzam…" : "Aktualizacje"}
    </button>
  );

  let banner: React.ReactNode = null;
  if (state.kind === "available") {
    banner = (
      <div className="update-banner">
        <div>
          <strong>Dostępna nowa wersja {state.update.version}</strong>
          <span className="muted"> (masz {version})</span>
          {state.update.body && <p className="muted notes">{state.update.body}</p>}
        </div>
        <div className="update-actions">
          {autoToggle}
          <button className="ghost" onClick={() => setState({ kind: "idle" })}>
            Później
          </button>
          <button className="primary" onClick={() => install(state.update)}>
            Zaktualizuj teraz
          </button>
        </div>
      </div>
    );
  } else if (state.kind === "downloading") {
    const pct = state.total ? Math.round((state.done / state.total) * 100) : null;
    banner = (
      <div className="update-banner">
        <div className="grow">
          <strong>Pobieram wersję {state.update.version}…</strong>
          <span className="muted"> {pct != null ? `${pct}%` : `${Math.round(state.done / 1048576)} MB`}</span>
          <div className={`progress ${pct == null ? "indeterminate" : ""}`}>
            <div style={{ width: `${pct ?? 0}%` }} />
          </div>
        </div>
      </div>
    );
  } else if (state.kind === "installing") {
    banner = (
      <div className="update-banner">
        <strong>Instaluję aktualizację, aplikacja zaraz uruchomi się ponownie…</strong>
      </div>
    );
  } else if (state.kind === "none") {
    banner = (
      <div className="update-banner">
        <span>Masz najnowszą wersję {version}.</span>
        <div className="update-actions">
          {autoToggle}
          <button className="ghost small" onClick={() => setState({ kind: "idle" })}>
            OK
          </button>
        </div>
      </div>
    );
  } else if (state.kind === "error") {
    banner = (
      <div className="update-banner error-banner">
        <span>Nie udało się sprawdzić aktualizacji: {state.message}</span>
        <button className="ghost small" onClick={() => setState({ kind: "idle" })}>
          OK
        </button>
      </div>
    );
  }

  return { button, banner };
}
