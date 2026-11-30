import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "./api";
import { AppContext, type AppState, type View } from "./context";
import { LangContext, STRINGS } from "./i18n";
import type { EngineStatus, JobUpdate, Preset, Settings } from "./types";
import { Icon, Logo } from "./ui";
import { useUpdater } from "./Updater";
import { ConvertView, type ViewHandle } from "./views/Convert";
import { OcrView } from "./views/Ocr";
import { PdfView } from "./views/Pdf";
import { PhotosView } from "./views/Photos";
import { PresetsView } from "./views/Presets";
import { SettingsView } from "./views/Settings";
import "./App.css";

const DEFAULT_SETTINGS: Settings = {
  theme: "system",
  language: "pl",
  explorerMenu: true,
  outputDir: null,
  checkUpdates: true,
};

const NAV: [View, string][] = [
  ["convert", "convert"],
  ["pdf", "pdf"],
  ["ocr", "ocr"],
  ["photos", "photos"],
  ["presets", "presets"],
];

function useSystemDark() {
  const [dark, setDark] = useState(() => window.matchMedia("(prefers-color-scheme: dark)").matches);
  useEffect(() => {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const on = (e: MediaQueryListEvent) => setDark(e.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);
  return dark;
}

export default function App() {
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [loaded, setLoaded] = useState(false);
  const [engines, setEngines] = useState<EngineStatus[]>([]);
  const [presets, setPresets] = useState<Preset[]>([]);
  const [jobs, setJobs] = useState<Record<string, JobUpdate>>({});
  const [view, setView] = useState<View>("convert");
  const [dragging, setDragging] = useState(false);
  const [incomingPreset, setIncomingPreset] = useState<{ p: Preset; n: number } | null>(null);
  const t = STRINGS[settings.language] ?? STRINGS.pl;

  const convertRef = useRef<ViewHandle>(null);
  const pdfRef = useRef<ViewHandle>(null);
  const ocrRef = useRef<ViewHandle>(null);
  const photosRef = useRef<ViewHandle>(null);
  const viewRef = useRef(view);
  viewRef.current = view;

  // motyw
  const systemDark = useSystemDark();
  const dark = settings.theme === "dark" || (settings.theme === "system" && systemDark);
  useEffect(() => {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
    document.documentElement.lang = settings.language;
  }, [dark, settings.language]);

  const updater = useUpdater(loaded ? settings.checkUpdates : null);

  const updateSettings = useCallback((patch: Partial<Settings>) => {
    setSettings((prev) => {
      const next = { ...prev, ...patch };
      api.setSettings(next).catch((e) => console.error("ustawienia", e));
      return next;
    });
  }, []);

  const savePresets = useCallback(async (p: Preset[]) => {
    setPresets(p);
    await api.savePresets(p);
  }, []);

  const markQueued = useCallback((ids: string[]) => {
    setJobs((prev) => {
      const next = { ...prev };
      for (const id of ids) next[id] = { id, status: "queued", progress: 0, output: null, error: null, engine: null };
      return next;
    });
  }, []);

  const sendToConvert = useCallback((paths: string[]) => {
    setView("convert");
    convertRef.current?.addPaths(paths);
  }, []);

  // pliki z Eksploratora („Otwórz w Konvert…”, „Otwórz za pomocą”)
  const takePending = useCallback(async () => {
    const files = await api.takePendingFiles();
    if (files.length) sendToConvert(files);
  }, [sendToConvert]);

  useEffect(() => {
    api.getSettings().then((s) => {
      setSettings(s);
      setLoaded(true);
    });
    api.getPresets().then(setPresets);
    api.listEngines().then(setEngines);
    takePending();
    const un = api.onFilesAdded(takePending);
    return () => {
      un.then((f) => f());
    };
  }, [takePending]);

  useEffect(() => {
    const un = api.onJobUpdate((u) =>
      setJobs((prev) => {
        const old = prev[u.id];
        return {
          ...prev,
          [u.id]: {
            ...u,
            progress: u.progress ?? (u.status === "running" ? (old?.progress ?? null) : null),
            output: u.output ?? old?.output ?? null,
            engine: u.engine ?? old?.engine ?? null,
          },
        };
      }),
    );
    return () => {
      un.then((f) => f());
    };
  }, []);

  // przeciągnij i upuść: pliki trafiają do otwartego widoku
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const kind = e.payload.type;
      if (kind === "enter" || kind === "over") setDragging(true);
      else if (kind === "leave") setDragging(false);
      else if (kind === "drop") {
        setDragging(false);
        const paths = e.payload.paths;
        const target = { pdf: pdfRef, ocr: ocrRef, photos: photosRef }[viewRef.current as "pdf" | "ocr" | "photos"];
        if (target) target.current?.addPaths(paths);
        else sendToConvert(paths);
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, [sendToConvert]);

  const state: AppState = useMemo(
    () => ({
      settings,
      updateSettings,
      engines,
      setEngines,
      presets,
      savePresets,
      jobs,
      markQueued,
      go: setView,
      usePreset: (p) => {
        setIncomingPreset((prev) => ({ p, n: (prev?.n ?? 0) + 1 }));
        setView("convert");
      },
      sendToConvert,
    }),
    [settings, updateSettings, engines, presets, savePresets, jobs, markQueued, sendToConvert],
  );

  const running = Object.values(jobs).filter((j) => j.status === "running" || j.status === "queued").length;

  return (
    <LangContext.Provider value={t}>
      <AppContext.Provider value={state}>
        <div className={`app ${dragging ? "is-dragging" : ""}`}>
          <nav className="side" aria-label="Konvert">
            <div className="brand">
              <Logo />
              <span>Konvert</span>
            </div>
            {NAV.map(([v, icon]) => (
              <button key={v} className={`nav ${view === v ? "on" : ""}`} aria-current={view === v ? "page" : undefined} onClick={() => setView(v)}>
                <Icon name={icon} />
                {t.nav[v]}
                {v === "convert" && running > 0 && <span className="nav-badge">{running}</span>}
              </button>
            ))}
            <div className="grow" />
            <button className={`nav ${view === "settings" ? "on" : ""}`} aria-current={view === "settings" ? "page" : undefined} onClick={() => setView("settings")}>
              <Icon name="settings" />
              {t.nav.settings}
            </button>
            <div className="ver">
              {updater.version && t.nav.version(updater.version)} ·{" "}
              <button className="link" disabled={updater.busy} onClick={updater.check}>
                {updater.checking ? t.nav.checking : t.nav.updates}
              </button>
            </div>
          </nav>

          <main className="main">
            <header className="topbar">
              <div className="grow" />
              <div className="theme-toggle" role="radiogroup" aria-label={t.settings.theme}>
                {(
                  [
                    ["light", "sun", t.settings.light],
                    ["dark", "moon", t.settings.dark],
                    ["system", "monitor", t.settings.system],
                  ] as const
                ).map(([v, icon, label]) => (
                  <button
                    key={v}
                    role="radio"
                    aria-checked={settings.theme === v}
                    className={settings.theme === v ? "on" : ""}
                    title={label}
                    onClick={() => updateSettings({ theme: v })}
                  >
                    <Icon name={icon} size={16} />
                    <span>{label}</span>
                  </button>
                ))}
              </div>
            </header>
            {updater.banner}
            {/* widoki zostają zamontowane, żeby nie tracić kolejki przy przełączaniu */}
            <div className="view" hidden={view !== "convert"}>
              <ConvertView handle={convertRef} preset={incomingPreset} />
            </div>
            <div className="view" hidden={view !== "pdf"}>
              <PdfView handle={pdfRef} />
            </div>
            <div className="view" hidden={view !== "ocr"}>
              <OcrView handle={ocrRef} />
            </div>
            <div className="view" hidden={view !== "photos"}>
              <PhotosView handle={photosRef} />
            </div>
            <div className="view" hidden={view !== "presets"}>
              <PresetsView />
            </div>
            <div className="view" hidden={view !== "settings"}>
              <SettingsView updater={updater} />
            </div>
          </main>

          {dragging && (
            <div className="drop-overlay" aria-hidden="true">
              <div>
                <Icon name="drop" size={32} />
                <strong>{t.common.dropHere}</strong>
              </div>
            </div>
          )}
        </div>
      </AppContext.Provider>
    </LangContext.Provider>
  );
}
