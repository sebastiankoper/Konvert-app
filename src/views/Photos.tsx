import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import { api, newId } from "../api";
import { useApp } from "../context";
import { useT } from "../i18n";
import { cleanOptions, dirOf, formatSize, joinPath } from "../labels";
import { OptionsEditor } from "../OptionsEditor";
import type { FileInfo, Options, Quality } from "../types";
import { DropArea, Icon, PageHead, Progress } from "../ui";
import type { ViewHandle } from "./Convert";

interface Photo extends FileInfo {
  thumb: string | null;
}

const FORMATS = ["jpg", "png", "webp", "avif", "heic"];
const GRID_LIMIT = 60;

export function PhotosView({ handle }: { handle: Ref<ViewHandle> }) {
  const t = useT();
  const app = useApp();
  const lang = app.settings.language;
  const [photos, setPhotos] = useState<Photo[]>([]);
  const [format, setFormat] = useState<string>("jpg");
  const [options, setOptions] = useState<Options>({ maxSide: 2560, imageQuality: 85, stripMetadata: true });
  const [estimate, setEstimate] = useState<number | null | "busy">(null);
  const [batch, setBatch] = useState<{ ids: string[]; dirs: string[] } | null>(null);
  const photosRef = useRef(photos);
  photosRef.current = photos;

  const addPaths = useCallback(async (paths: string[]) => {
    const known = new Set(photosRef.current.map((p) => p.path));
    const fresh = [...new Set(paths)].filter((p) => !known.has(p));
    if (!fresh.length) return;
    const infos = (await api.inspectFiles(fresh)).filter((f) => f.category === "image");
    if (!infos.length) return;
    setPhotos((prev) => [...prev, ...infos.map((f) => ({ ...f, thumb: null }))]);
    setBatch(null);
    // miniatury partiami, żeby siatka pojawiała się stopniowo
    const want = infos.slice(0, Math.max(0, GRID_LIMIT - photosRef.current.length));
    for (let i = 0; i < want.length; i += 6) {
      const part = want.slice(i, i + 6);
      try {
        const thumbs = await api.imageThumbnails(part.map((p) => p.path), 240);
        setPhotos((prev) => prev.map((p) => {
          const k = part.findIndex((x) => x.path === p.path);
          return k >= 0 ? { ...p, thumb: thumbs[k] } : p;
        }));
      } catch {
        /* bez miniatur – zostają kafelki z nazwą */
      }
    }
  }, []);
  useImperativeHandle(handle, () => ({ addPaths }), [addPaths]);

  const pick = async () => {
    const sel = await open({ multiple: true, directory: false, title: t.photos.add });
    if (sel) addPaths(Array.isArray(sel) ? sel : [sel]);
  };

  const total = photos.reduce((s, p) => s + p.size, 0);
  const target = (p: Photo) => (format === "keep" ? p.ext : format);

  // szacowany rozmiar po zmianie (z opóźnieniem, bo to próbne przetworzenie)
  const optKey = JSON.stringify([format, options, photos.map((p) => p.path)]);
  useEffect(() => {
    if (!photos.length) return;
    setEstimate("busy");
    let stale = false;
    const h = setTimeout(async () => {
      const counts = new Map<string, number>();
      photos.forEach((p) => counts.set(target(p), (counts.get(target(p)) ?? 0) + 1));
      const to = [...counts.entries()].sort((a, b) => b[1] - a[1])[0][0];
      try {
        const v = await api.estimateImages(photos.map((p) => p.path), to, "medium" as Quality, cleanOptions(options));
        if (!stale) setEstimate(v);
      } catch {
        if (!stale) setEstimate(null);
      }
    }, 700);
    return () => {
      stale = true;
      clearTimeout(h);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [optKey]);

  const process = async () => {
    const reqs = photos.map((p) => ({
      id: newId("img"),
      input: p.path,
      to: target(p),
      quality: "medium" as Quality,
      outputDir: joinPath(dirOf(p.path), "Konvert"),
      options: cleanOptions(options),
    }));
    app.markQueued(reqs.map((r) => r.id));
    setBatch({ ids: reqs.map((r) => r.id), dirs: [...new Set(reqs.map((r) => r.outputDir))] });
    await api.startJobs(reqs);
  };

  const progress = useMemo(() => {
    if (!batch) return null;
    let done = 0;
    let failed = 0;
    let sum = 0;
    for (const id of batch.ids) {
      const j = app.jobs[id];
      if (j?.status === "done") done++;
      else if (j?.status === "error" || j?.status === "cancelled") failed++;
      sum += j?.status === "done" || j?.status === "error" ? 1 : (j?.progress ?? 0);
    }
    return { done, failed, total: batch.ids.length, frac: sum / batch.ids.length, finished: done + failed === batch.ids.length };
  }, [batch, app.jobs]);

  if (!photos.length) {
    return (
      <>
        <PageHead title={t.photos.title} sub={t.photos.sub} />
        <DropArea text={t.photos.empty} onPick={pick} button={t.photos.add} />
      </>
    );
  }

  const shown = photos.slice(0, GRID_LIMIT);
  const busy = progress && !progress.finished;

  return (
    <>
      <PageHead title={t.photos.title} sub={t.photos.sub}>
        <button className="btn" onClick={pick}>
          <Icon name="plus" size={16} />
          {t.photos.add}
        </button>
      </PageHead>
      <div className="photos-layout">
        <section className="card panel">
          <div className="panel-head">
            <strong>{t.photos.summary(photos.length, formatSize(total, lang))}</strong>
            <div className="grow" />
            <button className="btn small" disabled={!!busy} onClick={() => (setPhotos([]), setBatch(null))}>
              {t.photos.clear}
            </button>
          </div>
          <ul className="photo-grid">
            {shown.map((p) => (
              <li key={p.path} title={p.name}>
                {p.thumb ? <img src={p.thumb} alt="" /> : <span className="photo-ph">{p.ext.toUpperCase()}</span>}
                <button className="icon tiny photo-x" disabled={!!busy} aria-label={t.common.remove} onClick={() => setPhotos((prev) => prev.filter((x) => x.path !== p.path))}>
                  <Icon name="close" size={12} />
                </button>
              </li>
            ))}
            {photos.length > GRID_LIMIT && <li className="photo-more">{t.photos.more(photos.length - GRID_LIMIT)}</li>}
          </ul>
        </section>

        <section className="card panel photo-side">
          <div className="before-after">
            <div>
              <span className="meta">{t.photos.before}</span>
              <strong>{formatSize(total, lang)}</strong>
            </div>
            <Icon name="arrow" size={18} />
            <div>
              <span className="meta">{t.photos.after}</span>
              <strong className="accent">{estimate === "busy" ? t.photos.estimating : estimate != null ? `~${formatSize(estimate, lang)}` : "–"}</strong>
            </div>
          </div>
          <div className="field">
            <label htmlFor="ph-fmt">{t.photos.format}</label>
            <select id="ph-fmt" className="inp" value={format} onChange={(e) => setFormat(e.target.value)}>
              <option value="keep">{t.photos.keepFormat}</option>
              {FORMATS.map((f) => (
                <option key={f} value={f}>
                  {f === "jpg" ? t.photos.jpgBest : f.toUpperCase()}
                </option>
              ))}
            </select>
          </div>
          <OptionsEditor from="image" to={format === "keep" ? "jpg" : format} value={options} onChange={setOptions} idPrefix="ph" />
          <p className="meta">{t.photos.saveTo(t.photos.subfolder)}</p>
          {progress && (
            <div className="batch-progress">
              {busy ? (
                <>
                  <Progress value={progress.frac} running />
                  <span className="meta">{t.photos.processing(progress.done + progress.failed, progress.total)}</span>
                </>
              ) : (
                <div className="batch-done">
                  <span className={progress.failed ? "err-text" : "ok-text"}>{t.photos.finished(progress.done, progress.failed)}</span>
                  {batch!.dirs.slice(0, 1).map((d) => (
                    <button key={d} className="btn small" onClick={() => openPath(d)}>
                      <Icon name="folder" size={14} />
                      {t.photos.openFolder}
                    </button>
                  ))}
                </div>
              )}
              {progress.failed > 0 &&
                batch!.ids
                  .map((id) => app.jobs[id])
                  .filter((j) => j?.status === "error")
                  .slice(0, 3)
                  .map((j) => (
                    <pre key={j!.id} className="error">
                      {j!.error}
                    </pre>
                  ))}
            </div>
          )}
          <button className="btn primary" disabled={!!busy} onClick={process}>
            {t.photos.process(photos.length)}
          </button>
        </section>
      </div>
    </>
  );
}
