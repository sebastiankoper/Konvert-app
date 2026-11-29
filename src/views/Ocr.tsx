import { useCallback, useEffect, useImperativeHandle, useRef, useState, type Ref } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, newId } from "../api";
import { useApp } from "../context";
import { useT } from "../i18n";
import { baseName, extOf } from "../labels";
import type { OcrFormat, OcrPreviewPage } from "../types";
import { Check, DropArea, Icon, JobRow, PageHead } from "../ui";
import type { ViewHandle } from "./Convert";

const SCAN_EXT = new Set(["pdf", "jpg", "jpeg", "png", "tif", "tiff", "bmp", "webp", "heic", "gif"]);
/** Poniżej tej pewności słowo jest podświetlane do sprawdzenia. */
const LOW_CONF = 70;

export function OcrView({ handle }: { handle: Ref<ViewHandle> }) {
  const t = useT();
  const app = useApp();
  const [file, setFile] = useState<string | null>(null);
  const [lang, setLang] = useState("pol+eng");
  const [deskew, setDeskew] = useState(true);
  const [format, setFormat] = useState<OcrFormat>("docx");
  const [pages, setPages] = useState<OcrPreviewPage[] | null>(null);
  const [texts, setTexts] = useState<string[]>([]);
  const [current, setCurrent] = useState(0);
  const [progress, setProgress] = useState<{ done: number; total: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [started, setStarted] = useState<{ id: string; label: string }[]>([]);
  const run = useRef(0);

  useEffect(() => {
    const un = api.onOcrProgress((p) => setProgress(p));
    return () => {
      un.then((f) => f());
    };
  }, []);

  const recognize = useCallback(async (path: string, l: string, d: boolean) => {
    const my = ++run.current;
    setPages(null);
    setError(null);
    setCurrent(0);
    setProgress({ done: 0, total: 0 });
    try {
      const res = await api.ocrPreview(path, l, d);
      if (my !== run.current) return;
      setPages(res);
      setTexts(res.map((p) => p.text));
    } catch (e) {
      if (my === run.current) setError(String(e));
    } finally {
      if (my === run.current) setProgress(null);
    }
  }, []);

  const choose = useCallback(
    (path: string) => {
      setFile(path);
      recognize(path, lang, deskew);
    },
    [recognize, lang, deskew],
  );

  useImperativeHandle(
    handle,
    () => ({
      addPaths: (paths: string[]) => {
        const p = paths.find((x) => SCAN_EXT.has(extOf(x)));
        if (p) choose(p);
      },
    }),
    [choose],
  );

  const pick = async () => {
    const sel = await open({
      multiple: false,
      directory: false,
      title: t.ocr.choose,
      filters: [{ name: "Skan", extensions: [...SCAN_EXT] }],
    });
    if (typeof sel === "string") choose(sel);
  };

  const save = async () => {
    if (!file || !pages) return;
    const edited = texts.some((x, i) => x !== pages[i].text);
    const id = newId("ocr");
    app.markQueued([id]);
    setStarted((prev) => [{ id, label: `${t.ocr.formats[format][0]} · ${baseName(file)}` }, ...prev]);
    await api.startTools([
      {
        id,
        outputDir: app.settings.outputDir,
        tool: {
          kind: "ocr",
          input: file,
          lang,
          format,
          deskew,
          // poprawiony tekst trafia do Worda i TXT; PDF powstaje z obrazu skanu
          text: edited && format !== "pdf" ? texts.join("\n\n\f") : null,
        },
      },
    ]);
  };

  const page = pages?.[current];
  const busy = progress !== null;

  return (
    <>
      <PageHead title={t.ocr.title} sub={t.ocr.sub}>
        {file && (
          <button className="btn" onClick={pick}>
            {t.ocr.choose}
          </button>
        )}
      </PageHead>

      {!file ? (
        <DropArea text={t.ocr.empty} onPick={pick} button={t.ocr.choose} />
      ) : (
        <div className="ocr-layout">
          <section className="card ocr-preview">
            <div className="panel-head">
              <strong title={file}>{baseName(file)}</strong>
              {pages && pages.length > 0 && <span className="meta">{t.ocr.page(current + 1, pages.length)}</span>}
              <div className="grow" />
              {pages && pages.length > 1 && (
                <>
                  <button className="icon" aria-label="←" disabled={current === 0} onClick={() => setCurrent((c) => c - 1)}>
                    <Icon name="left" size={16} />
                  </button>
                  <button className="icon" aria-label="→" disabled={current >= pages.length - 1} onClick={() => setCurrent((c) => c + 1)}>
                    <Icon name="right" size={16} />
                  </button>
                </>
              )}
            </div>
            <div className="scan">
              {busy && (
                <div className="scan-busy">
                  <div className="spinner" />
                  <span>{t.ocr.recognizing(progress!.done, progress!.total)}</span>
                </div>
              )}
              {error && <pre className="error">{error}</pre>}
              {page && (
                <div className="scan-page">
                  <img src={page.image} alt="" />
                  {page.words
                    .filter((w) => w.conf < LOW_CONF && w.text.trim())
                    .map((w, i) => (
                      <span
                        key={i}
                        className="low-word"
                        title={`${w.text} · ${Math.round(w.conf)}%`}
                        style={{
                          left: `${(w.x / page.width) * 100}%`,
                          top: `${(w.y / page.height) * 100}%`,
                          width: `${(w.w / page.width) * 100}%`,
                          height: `${(w.h / page.height) * 100}%`,
                        }}
                      />
                    ))}
                </div>
              )}
            </div>
          </section>

          <section className="card ocr-side">
            <div className="field">
              <label htmlFor="ocr-text">{t.ocr.recognized}</label>
              <textarea
                id="ocr-text"
                className="inp ocr-text"
                value={texts[current] ?? ""}
                disabled={!page}
                onChange={(e) => setTexts((prev) => prev.map((x, i) => (i === current ? e.target.value : x)))}
              />
              <span className="meta">
                <mark className="low-mark">{t.ocr.low}</mark> {t.ocr.lowHint}
              </span>
            </div>
            <div className="field">
              <label htmlFor="ocr-lang">{t.ocr.language}</label>
              <select id="ocr-lang" className="inp" value={lang} onChange={(e) => setLang(e.target.value)}>
                {Object.entries(t.ocr.langs).map(([k, v]) => (
                  <option key={k} value={k}>
                    {v}
                  </option>
                ))}
              </select>
            </div>
            <Check checked={deskew} onChange={setDeskew} label={t.ocr.deskew} />
            <button className="btn small" disabled={busy} onClick={() => recognize(file, lang, deskew)}>
              <Icon name="rotate" size={14} />
              {t.ocr.again}
            </button>
            <div className="field">
              <span className="field-label">{t.ocr.saveAs}</span>
              <div className="choice-list">
                {(["docx", "pdf", "txt"] as OcrFormat[]).map((f) => (
                  <label key={f} className={`choice ${format === f ? "on" : ""}`}>
                    <input type="radio" checked={format === f} onChange={() => setFormat(f)} />
                    <strong>{t.ocr.formats[f][0]}</strong>
                    <small>{t.ocr.formats[f][1]}</small>
                  </label>
                ))}
              </div>
              {format === "pdf" && <span className="meta">{t.ocr.pdfNote}</span>}
            </div>
            <button className="btn primary" disabled={!pages || busy} onClick={save}>
              {t.ocr.save}
            </button>
          </section>
        </div>
      )}

      {started.length > 0 && (
        <section className="card panel">
          <ul className="jobs">
            {started.map((s) => (
              <JobRow key={s.id} label={s.label} job={app.jobs[s.id]} onCancel={() => api.cancelJob(s.id)} />
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
