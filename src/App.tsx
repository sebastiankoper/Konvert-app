import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { api } from "./api";
import { CATEGORY_LABEL, defaultTarget, formatSize, statusLabel } from "./labels";
import type { Category, EngineStatus, JobUpdate, Quality, QueueItem, TargetOption } from "./types";
import { useUpdater } from "./Updater";
import "./App.css";

let keyCounter = 0;
const newKey = () => `f${Date.now().toString(36)}${(keyCounter++).toString(36)}`;

const isActive = (i: QueueItem) => i.status === "queued" || i.status === "running";

function App() {
  const [items, setItems] = useState<QueueItem[]>([]);
  const [engines, setEngines] = useState<EngineStatus[]>([]);
  const [quality, setQuality] = useState<Quality>("medium");
  const [outputDir, setOutputDir] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const [showEngines, setShowEngines] = useState(false);
  const updater = useUpdater();
  const itemsRef = useRef(items);
  itemsRef.current = items;

  const addPaths = useCallback(async (paths: string[]) => {
    const known = new Set(itemsRef.current.map((i) => i.path));
    const fresh = paths.filter((p) => !known.has(p));
    if (fresh.length === 0) return;
    const infos = await api.inspectFiles(fresh);
    setItems((prev) => [
      ...prev,
      ...infos.map<QueueItem>((f) => ({
        ...f,
        key: newKey(),
        target: defaultTarget(f.category, f.ext, f.targets),
        status: "idle",
        progress: null,
        jobId: null,
        output: null,
        error: null,
        engine: null,
      })),
    ]);
  }, []);

  // Silniki i pliki przekazane przy uruchomieniu
  useEffect(() => {
    api.listEngines().then(setEngines);
    api.initialFiles().then((f) => {
      if (f.length) addPaths(f);
    });
  }, [addPaths]);

  // Przeciągnij i upuść (zdarzenia okna Tauri dają pełne ścieżki plików)
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      const t = e.payload.type;
      if (t === "enter" || t === "over") setDragging(true);
      else if (t === "leave") setDragging(false);
      else if (t === "drop") {
        setDragging(false);
        addPaths(e.payload.paths);
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, [addPaths]);

  // Postęp zadań
  useEffect(() => {
    const un = api.onJobUpdate((u: JobUpdate) => {
      setItems((prev) =>
        prev.map((i) =>
          i.jobId === u.id
            ? {
                ...i,
                status: u.status,
                progress: u.progress ?? (u.status === "running" ? i.progress : null),
                output: u.output ?? i.output,
                error: u.error,
                engine: u.engine ?? i.engine,
              }
            : i,
        ),
      );
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const pickFiles = async () => {
    const sel = await open({ multiple: true, directory: false, title: "Wybierz pliki do konwersji" });
    if (sel) addPaths(Array.isArray(sel) ? sel : [sel]);
  };

  const pickOutputDir = async () => {
    const sel = await open({ directory: true, title: "Folder na skonwertowane pliki" });
    if (typeof sel === "string") setOutputDir(sel);
  };

  const setTarget = (key: string, target: string) =>
    setItems((prev) => prev.map((i) => (i.key === key ? { ...i, target } : i)));

  const ready = items.filter((i) => !isActive(i) && i.status !== "done" && i.target && isAvailable(i));

  const convert = async (only?: QueueItem[]) => {
    const batch = only ?? ready;
    if (batch.length === 0) return;
    const jobIds = new Map(batch.map((i) => [i.key, `${i.key}-${Date.now().toString(36)}`]));
    setItems((prev) =>
      prev.map((i) =>
        jobIds.has(i.key)
          ? { ...i, jobId: jobIds.get(i.key)!, status: "queued", progress: 0, error: null, output: null }
          : i,
      ),
    );
    await api.startJobs(
      batch.map((i) => ({
        id: jobIds.get(i.key)!,
        input: i.path,
        to: i.target!,
        quality,
        outputDir,
      })),
    );
  };

  const remove = (key: string) => setItems((prev) => prev.filter((i) => i.key !== key));
  const clearFinished = () => setItems((prev) => prev.filter((i) => isActive(i) || i.status === "idle"));

  // Wspólny format docelowy dla wszystkich plików, które go obsługują
  const bulkOptions = useMemo(() => {
    const m = new Map<string, TargetOption>();
    for (const i of items) {
      if (isActive(i)) continue;
      for (const t of i.targets) if (t.available && !m.has(t.format)) m.set(t.format, t);
    }
    return groupByCategory([...m.values()]);
  }, [items]);

  const applyBulk = (format: string) =>
    setItems((prev) =>
      prev.map((i) =>
        !isActive(i) && i.targets.some((t) => t.format === format && t.available)
          ? { ...i, target: format, status: i.status === "done" ? "idle" : i.status }
          : i,
      ),
    );

  // Wersja z silnikami w zestawie: pokazujemy tylko to, co naprawdę działa.
  const bundledBuild = engines.some((e) => e.bundled);
  const shownEngines = bundledBuild ? engines.filter((e) => e.available) : engines;
  const availableEngines = shownEngines.filter((e) => e.available).length;

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <LogoMark />
          <div>
            <h1>Konvert</h1>
            <p>Zmienia format plików na Twoim komputerze, bez wysyłania ich do sieci</p>
          </div>
        </div>
        <div className="top-actions">
          {updater.button}
          <button className="ghost" onClick={() => setShowEngines((v) => !v)}>
            {bundledBuild ? `Silniki (${availableEngines})` : `Silniki ${availableEngines}/${engines.length}`}
          </button>
        </div>
      </header>

      {updater.banner}

      {showEngines && (
        <EnginesPanel
          engines={shownEngines}
          bundled={bundledBuild}
          onRefresh={async () => {
            setEngines(await api.redetectEngines());
            // odśwież dostępne formaty dla plików w kolejce
            const infos = await api.inspectFiles(itemsRef.current.map((i) => i.path));
            const byPath = new Map(infos.map((f) => [f.path, f]));
            setItems((prev) =>
              prev.map((i) => {
                const f = byPath.get(i.path);
                if (!f) return i;
                const stillOk = f.targets.some((t) => t.format === i.target && t.available);
                return { ...i, targets: f.targets, target: stillOk ? i.target : defaultTarget(f.category, f.ext, f.targets) };
              }),
            );
          }}
        />
      )}

      <section
        className={`dropzone ${dragging ? "dragging" : ""} ${items.length ? "compact" : ""}`}
        onClick={pickFiles}
        role="button"
        tabIndex={0}
        onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && pickFiles()}
      >
        <div className="drop-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
            <path d="M12 4v11" />
            <path d="m7 10 5 5 5-5" />
            <path d="M5 20h14" />
          </svg>
        </div>
        <div className="drop-text">
          <strong>{items.length ? "Dodaj kolejne pliki" : "Upuść pliki, aby zmienić ich format"}</strong>
          <span>albo kliknij i wybierz je z dysku</span>
        </div>
        {!items.length && (
          <ul className="formats-strip" aria-label="Obsługiwane rodzaje plików">
            {(["image", "audio", "video", "document", "spreadsheet", "presentation", "pdf", "ebook", "markup", "data"] as Category[]).map((c) => (
              <li key={c} className={`cat-${c}`}>
                {CATEGORY_LABEL[c]}
              </li>
            ))}
          </ul>
        )}
      </section>

      {items.length > 0 && (
        <>
          <div className="toolbar">
            <label>
              Wszystkie na
              <select value="" onChange={(e) => e.target.value && applyBulk(e.target.value)}>
                <option value="">wybierz…</option>
                {bulkOptions.map(([cat, opts]) => (
                  <optgroup key={cat} label={CATEGORY_LABEL[cat]}>
                    {opts.map((t) => (
                      <option key={t.format} value={t.format}>
                        {t.format.toUpperCase()}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
            </label>
            <label>
              Jakość
              <select value={quality} onChange={(e) => setQuality(e.target.value as Quality)}>
                <option value="low">Niska, mniejsze pliki</option>
                <option value="medium">Średnia</option>
                <option value="high">Wysoka</option>
              </select>
            </label>
            <div className="outdir">
              <span>Zapisz w:</span>
              <button className="link" onClick={pickOutputDir} title={outputDir ?? undefined}>
                {outputDir ? shortPath(outputDir) : "folderze oryginału"}
              </button>
              {outputDir && (
                <button className="link muted" onClick={() => setOutputDir(null)}>
                  (przywróć)
                </button>
              )}
            </div>
            <div className="spacer" />
            {items.some((i) => !isActive(i) && i.status !== "idle") && (
              <button className="ghost" onClick={clearFinished}>
                Wyczyść zakończone
              </button>
            )}
            <button className="primary" onClick={() => convert()} disabled={ready.length === 0}>
              Konwertuj {ready.length > 0 && `(${ready.length})`}
            </button>
          </div>

          <ul className="queue">
            {items.map((i) => (
              <QueueRow
                key={i.key}
                item={i}
                onTarget={(t) => setTarget(i.key, t)}
                onRemove={() => remove(i.key)}
                onCancel={() => i.jobId && api.cancelJob(i.jobId)}
                onRetry={() => convert([i])}
                hideUnavailable={bundledBuild}
              />
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

function isAvailable(i: QueueItem) {
  return i.targets.some((t) => t.format === i.target && t.available);
}

function groupByCategory(targets: TargetOption[]): [Category, TargetOption[]][] {
  const m = new Map<Category, TargetOption[]>();
  for (const t of targets) {
    if (!m.has(t.category)) m.set(t.category, []);
    m.get(t.category)!.push(t);
  }
  return [...m.entries()];
}

function pluralConversions(n: number) {
  const word =
    n === 1 ? "konwersja" : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? "konwersje" : "konwersji";
  return `${n} ${word}`;
}

function shortPath(p: string) {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts.length > 2 ? `…/${parts.slice(-2).join("/")}` : p;
}

function QueueRow({
  item,
  onTarget,
  onRemove,
  onCancel,
  onRetry,
  hideUnavailable,
}: {
  item: QueueItem;
  onTarget: (t: string) => void;
  onRemove: () => void;
  onCancel: () => void;
  onRetry: () => void;
  hideUnavailable: boolean;
}) {
  const active = isActive(item);
  const groups = groupByCategory(
    item.targets.filter((t) => t.format !== item.ext && (t.available || !hideUnavailable)),
  );
  const pct = item.progress != null ? Math.round(item.progress * 100) : null;
  const indeterminate = item.status === "running" && (pct === null || pct === 0);

  return (
    <li className={`row status-${item.status}`}>
      <div className={`tile cat-${item.category ?? "unknown"}`} aria-hidden="true">
        {item.ext ? item.ext.toUpperCase().slice(0, 4) : "?"}
      </div>
      <div className="file-main">
        <div className="file-name" title={item.path}>
          {item.name}
        </div>
        <div className="file-meta">
          <span>{formatSize(item.size)}</span>
          {item.engine && <span>przez {item.engine}</span>}
        </div>
        {(active || item.status === "done") && (
          <div className={`progress ${indeterminate ? "indeterminate" : ""}`}>
            <div style={{ width: `${item.status === "done" ? 100 : pct ?? 0}%` }} />
          </div>
        )}
        {item.status === "error" && <pre className="error">{item.error}</pre>}
      </div>

      <div className="file-target">
        <svg className="arrow" viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M4 12h15" />
          <path d="m13 6 6 6-6 6" />
        </svg>
        {item.targets.length === 0 ? (
          <span className="muted">Nieobsługiwany format</span>
        ) : (
          <select value={item.target ?? ""} disabled={active} onChange={(e) => onTarget(e.target.value)}>
            {!item.target && <option value="">wybierz</option>}
            {groups.map(([cat, opts]) => (
              <optgroup key={cat} label={CATEGORY_LABEL[cat]}>
                {opts.map((t) => (
                  <option key={t.format} value={t.format} disabled={!t.available}>
                    {t.format.toUpperCase()} {t.available ? "" : `(wymaga: ${t.engineName})`}
                  </option>
                ))}
              </optgroup>
            ))}
          </select>
        )}
      </div>

      <div className="file-status">{statusLabel(item)}</div>

      <div className="file-actions">
        {active && (
          <button className="ghost small" onClick={onCancel}>
            Anuluj
          </button>
        )}
        {item.status === "done" && item.output && (
          <button className="ghost small" onClick={() => revealItemInDir(item.output!)}>
            Pokaż
          </button>
        )}
        {(item.status === "error" || item.status === "cancelled") && (
          <button className="ghost small" onClick={onRetry}>
            Ponów
          </button>
        )}
        {!active && (
          <button className="icon" onClick={onRemove} title="Usuń z listy">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" aria-hidden="true">
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
        )}
      </div>
    </li>
  );
}

function EnginesPanel({
  engines,
  bundled,
  onRefresh,
}: {
  engines: EngineStatus[];
  bundled: boolean;
  onRefresh: () => void;
}) {
  return (
    <section className="engines">
      <div className="engines-head">
        <div>
          <strong>Silniki konwersji</strong>
          <p className="muted">
            {bundled
              ? "Wszystkie silniki są wbudowane w Konvert i działają na Twoim komputerze. Nie musisz niczego instalować."
              : "Konvert korzysta z darmowych programów zainstalowanych w systemie. Zainstaluj brakujące, aby odblokować więcej formatów, a potem kliknij „Wykryj ponownie”."}
          </p>
        </div>
        {!bundled && (
          <button className="ghost" onClick={onRefresh}>
            Wykryj ponownie
          </button>
        )}
      </div>
      <ul>
        {engines.map((e) => (
          <li key={e.id} className={e.available ? "ok" : "missing"}>
            <span className="dot" />
            <span className="engine-name">{e.name}</span>
            <span className="muted">{pluralConversions(e.conversionCount)}</span>
            <span className="engine-path" title={e.path ?? undefined}>
              {!e.available ? "nie znaleziono" : e.path === "builtin" || e.bundled ? "wbudowany" : e.path}
            </span>
            {!e.available && e.homepage && (
              <a
                href={e.homepage}
                onClick={(ev) => {
                  ev.preventDefault();
                  openUrl(e.homepage);
                }}
              >
                Pobierz
              </a>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}

function LogoMark() {
  return (
    <svg className="logo" viewBox="0 0 40 40" width="40" height="40" aria-hidden="true">
      <rect x="4" y="8" width="20" height="24" rx="5" fill="var(--accent-soft)" stroke="var(--accent)" strokeWidth="1.6" />
      <rect x="16" y="8" width="20" height="24" rx="5" fill="var(--accent)" />
      <path d="M22 20h8m-3-3 3 3-3 3" fill="none" stroke="#fff" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

export default App;
