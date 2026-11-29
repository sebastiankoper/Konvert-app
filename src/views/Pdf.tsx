import { useCallback, useImperativeHandle, useRef, useState, type Ref } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, newId } from "../api";
import { useApp } from "../context";
import { useT } from "../i18n";
import { baseName, extOf } from "../labels";
import type { PdfPage, Quality, Tool } from "../types";
import { Check, DropArea, Icon, JobRow, PageHead } from "../ui";
import type { ViewHandle } from "./Convert";

type ToolKey = "merge" | "split" | "compress" | "pages" | "password" | "pdfa";
const TOOLS: [ToolKey, string][] = [
  ["merge", "merge"],
  ["split", "split"],
  ["compress", "compress"],
  ["pages", "pages"],
  ["password", "lock"],
  ["pdfa", "stamp"],
];

interface PageItem {
  key: string;
  path: string;
  page: number;
  rotate: number;
  deleted: boolean;
  thumb: string | null;
}

interface Started {
  id: string;
  label: string;
}

export function PdfView({ handle }: { handle: Ref<ViewHandle> }) {
  const t = useT();
  const app = useApp();
  const [tool, setTool] = useState<ToolKey>("merge");
  const [files, setFiles] = useState<string[]>([]);
  const [pages, setPages] = useState<PageItem[]>([]);
  const [loading, setLoading] = useState(0);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [started, setStarted] = useState<Started[]>([]);
  // ustawienia narzędzi
  const [compressResult, setCompressResult] = useState(false);
  const [protect, setProtect] = useState(false);
  const [pw, setPw] = useState("");
  const [pw2, setPw2] = useState("");
  const [splitMode, setSplitMode] = useState<"each" | "ranges">("each");
  const [ranges, setRanges] = useState("");
  const [level, setLevel] = useState<Quality>("medium");
  const [pwMode, setPwMode] = useState<"add" | "remove">("add");

  const multi = tool === "merge" || tool === "compress" || tool === "pdfa";
  const withPages = tool === "merge" || tool === "pages";
  const filesRef = useRef(files);
  filesRef.current = files;
  const toolRef = useRef(tool);
  toolRef.current = tool;

  const loadThumbs = useCallback(async (path: string) => {
    setLoading((n) => n + 1);
    try {
      const thumbs = await api.pdfThumbnails(path);
      setPages((prev) => [
        ...prev,
        ...thumbs.map((thumb, i) => ({ key: newId("p"), path, page: i + 1, rotate: 0, deleted: false, thumb })),
      ]);
    } catch (e) {
      setLoadError(`${baseName(path)}: ${String(e)}`);
    } finally {
      setLoading((n) => n - 1);
    }
  }, []);

  const addPaths = useCallback(
    (paths: string[]) => {
      const pdfs = paths.filter((p) => extOf(p) === "pdf");
      if (!pdfs.length) return;
      const cur = toolRef.current;
      const isMulti = cur === "merge" || cur === "compress" || cur === "pdfa";
      const needPages = cur === "merge" || cur === "pages";
      setLoadError(null);
      if (isMulti) {
        const fresh = pdfs.filter((p) => !filesRef.current.includes(p));
        setFiles((prev) => [...prev, ...fresh]);
        if (needPages) fresh.forEach(loadThumbs);
      } else {
        setFiles([pdfs[0]]);
        setPages([]);
        if (needPages) loadThumbs(pdfs[0]);
      }
    },
    [loadThumbs],
  );
  useImperativeHandle(handle, () => ({ addPaths }), [addPaths]);

  const switchTool = (k: ToolKey) => {
    if (k === tool) return;
    const nextMulti = k === "merge" || k === "compress" || k === "pdfa";
    const keep = nextMulti ? files : files.slice(0, 1);
    setTool(k);
    setFiles(keep);
    setPages([]);
    setLoadError(null);
    if (k === "merge" || k === "pages") keep.forEach(loadThumbs);
  };

  const pick = async () => {
    const sel = await open({ multiple: multi, directory: false, title: t.pdf.choosePdf, filters: [{ name: "PDF", extensions: ["pdf"] }] });
    if (sel) addPaths(Array.isArray(sel) ? sel : [sel]);
  };

  const removeFile = (path: string) => {
    setFiles((prev) => prev.filter((p) => p !== path));
    setPages((prev) => prev.filter((p) => p.path !== path));
  };

  const run = async (tools: Tool[], label: (tool: Tool) => string) => {
    const jobs = tools.map((tool) => ({ id: newId("pdf"), tool, outputDir: app.settings.outputDir }));
    app.markQueued(jobs.map((j) => j.id));
    setStarted((prev) => [...jobs.map((j) => ({ id: j.id, label: label(j.tool) })), ...prev]);
    await api.startTools(jobs);
  };

  const pwOk = !protect || (pw.length > 0 && pw === pw2);
  const livePages = pages.filter((p) => !p.deleted);

  const save = () => {
    const title = t.pdf.tools[tool][0];
    const lbl = (f: string) => `${title} · ${baseName(f)}`;
    switch (tool) {
      case "merge":
      case "pages": {
        const list: PdfPage[] = livePages.map((p) => ({ path: p.path, page: p.page, rotate: p.rotate }));
        return run([{ kind: "pdfCompose", pages: list, compress: compressResult ? "medium" : null, password: protect ? pw : null }], () => lbl(files[0]));
      }
      case "split":
        return run([{ kind: "pdfSplit", input: files[0], ranges: splitMode === "ranges" ? ranges : null }], () => lbl(files[0]));
      case "compress":
        return run(
          files.map((f) => ({ kind: "pdfCompress", input: f, level })),
          (x) => lbl((x as { input: string }).input),
        );
      case "password":
        return run([pwMode === "add" ? { kind: "pdfProtect", input: files[0], password: pw } : { kind: "pdfUnlock", input: files[0], password: pw }], () => lbl(files[0]));
      case "pdfa":
        return run(
          files.map((f) => ({ kind: "pdfA", input: f })),
          (x) => lbl((x as { input: string }).input),
        );
    }
  };

  const canSave =
    files.length > 0 &&
    loading === 0 &&
    (tool === "merge" || tool === "pages"
      ? livePages.length > 0 && pwOk
      : tool === "split"
        ? splitMode === "each" || ranges.trim() !== ""
        : tool === "password"
          ? pw.length > 0 && (pwMode === "remove" || pw === pw2)
          : true);

  const saveLabel =
    tool === "merge"
      ? t.pdf.mergeSave
      : tool === "pages"
        ? t.pdf.pagesSave
        : tool === "split"
          ? t.pdf.splitSave
          : tool === "compress"
            ? t.pdf.compressSave(files.length)
            : tool === "password"
              ? t.pdf.passwordSave
              : t.pdf.pdfaSave(files.length);

  return (
    <>
      <PageHead title={t.pdf.title} sub={t.pdf.sub} />
      <div className="tool-grid" role="tablist">
        {TOOLS.map(([k, icon]) => (
          <button key={k} role="tab" aria-selected={tool === k} className={`tool-card ${tool === k ? "on" : ""}`} onClick={() => switchTool(k)}>
            <span className="tool-icon">
              <Icon name={icon} size={20} />
            </span>
            <strong>{t.pdf.tools[k][0]}</strong>
            <small>{t.pdf.tools[k][1]}</small>
          </button>
        ))}
      </div>

      {files.length === 0 ? (
        <DropArea text={withPages && tool === "merge" ? t.pdf.emptyMerge : tool === "pages" ? t.pdf.emptyPages : t.pdf.choosePdf} onPick={pick} button={multi ? t.pdf.addPdf : t.pdf.choosePdf} />
      ) : (
        <section className="card panel">
          <div className="panel-head">
            <strong>
              {tool === "merge"
                ? t.pdf.mergeHead(files.length, livePages.length)
                : tool === "pages"
                  ? `${baseName(files[0])} · ${t.pdf.pagesHead(livePages.length)}`
                  : multi
                    ? t.common.files(files.length)
                    : baseName(files[0])}
            </strong>
            {withPages && pages.length > 0 && <span className="meta">{t.pdf.dragHint}</span>}
            <div className="grow" />
            <button className="btn small" onClick={pick}>
              <Icon name="plus" size={14} />
              {multi ? t.pdf.addPdf : t.common.change}
            </button>
          </div>

          {!withPages && (
            <ul className="file-chips">
              {files.map((f) => (
                <li key={f} className="chip file-chip">
                  {baseName(f)}
                  <button className="icon tiny" aria-label={t.common.remove} onClick={() => removeFile(f)}>
                    <Icon name="close" size={12} />
                  </button>
                </li>
              ))}
            </ul>
          )}

          {withPages && (
            <>
              {tool === "merge" && files.length > 1 && (
                <ul className="file-chips">
                  {files.map((f, i) => (
                    <li key={f} className={`chip file-chip src-${i % 6}`}>
                      {baseName(f)}
                      <button className="icon tiny" aria-label={t.common.remove} onClick={() => removeFile(f)}>
                        <Icon name="close" size={12} />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              <PageGrid pages={pages} files={files} setPages={setPages} />
              {loading > 0 && <p className="meta">{t.pdf.loadingPages}</p>}
            </>
          )}
          {loadError && <pre className="error">{loadError}</pre>}

          <div className="panel-opts">
            {withPages && (
              <>
                <Check checked={compressResult} onChange={setCompressResult} label={t.pdf.compressResult} />
                <Check checked={protect} onChange={setProtect} label={t.pdf.protect} />
                {protect && <Passwords pw={pw} pw2={pw2} setPw={setPw} setPw2={setPw2} />}
              </>
            )}
            {tool === "split" && (
              <div className="radios">
                <label className="radio">
                  <input type="radio" checked={splitMode === "each"} onChange={() => setSplitMode("each")} />
                  {t.pdf.splitEach}
                </label>
                <label className="radio">
                  <input type="radio" checked={splitMode === "ranges"} onChange={() => setSplitMode("ranges")} />
                  {t.pdf.splitRanges}
                </label>
                {splitMode === "ranges" && <input className="inp" aria-label={t.pdf.splitRanges} placeholder={t.pdf.rangesHint} value={ranges} onChange={(e) => setRanges(e.target.value)} />}
              </div>
            )}
            {tool === "compress" && (
              <div className="choice-list">
                {(["low", "medium", "high"] as Quality[]).map((q) => (
                  <label key={q} className={`choice ${level === q ? "on" : ""}`}>
                    <input type="radio" checked={level === q} onChange={() => setLevel(q)} />
                    <strong>{t.pdf.levels[q][0]}</strong>
                    <small>{t.pdf.levels[q][1]}</small>
                  </label>
                ))}
              </div>
            )}
            {tool === "password" && (
              <>
                <div className="radios">
                  <label className="radio">
                    <input type="radio" checked={pwMode === "add"} onChange={() => setPwMode("add")} />
                    {t.pdf.addPassword}
                  </label>
                  <label className="radio">
                    <input type="radio" checked={pwMode === "remove"} onChange={() => setPwMode("remove")} />
                    {t.pdf.removePassword}
                  </label>
                </div>
                {pwMode === "add" ? (
                  <Passwords pw={pw} pw2={pw2} setPw={setPw} setPw2={setPw2} />
                ) : (
                  <div className="field narrow">
                    <label htmlFor="pdf-pw-cur">{t.pdf.currentPassword}</label>
                    <input id="pdf-pw-cur" type="password" className="inp" value={pw} onChange={(e) => setPw(e.target.value)} />
                  </div>
                )}
              </>
            )}
            {tool === "pdfa" && <p className="meta">{t.pdf.pdfaInfo}</p>}
          </div>

          <div className="panel-foot">
            <div className="grow" />
            <button className="btn primary" disabled={!canSave} onClick={save}>
              {saveLabel}
            </button>
          </div>
        </section>
      )}

      {started.length > 0 && (
        <section className="card panel">
          <div className="panel-head">
            <strong>{t.pdf.results}</strong>
          </div>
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

function Passwords({ pw, pw2, setPw, setPw2 }: { pw: string; pw2: string; setPw: (v: string) => void; setPw2: (v: string) => void }) {
  const t = useT();
  return (
    <div className="pw-row">
      <div className="field narrow">
        <label htmlFor="pdf-pw">{t.pdf.password}</label>
        <input id="pdf-pw" type="password" className="inp" value={pw} onChange={(e) => setPw(e.target.value)} autoComplete="new-password" />
      </div>
      <div className="field narrow">
        <label htmlFor="pdf-pw2">{t.pdf.passwordRepeat}</label>
        <input id="pdf-pw2" type="password" className={`inp ${pw2 && pw !== pw2 ? "bad" : ""}`} value={pw2} onChange={(e) => setPw2(e.target.value)} autoComplete="new-password" />
      </div>
      {pw2 && pw !== pw2 && <span className="meta err-text">{t.pdf.passwordsDiffer}</span>}
    </div>
  );
}

/** Siatka miniatur stron: przeciąganie myszą zmienia kolejność (bez HTML5 DnD, który w oknie Tauri przechwytuje upuszczanie plików). */
function PageGrid({ pages, files, setPages }: { pages: PageItem[]; files: string[]; setPages: (f: (p: PageItem[]) => PageItem[]) => void }) {
  const t = useT();
  const [dragKey, setDragKey] = useState<string | null>(null);
  const moved = useRef(false);

  const onPointerDown = (e: React.PointerEvent, key: string) => {
    if ((e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    moved.current = false;
    setDragKey(key);
    const move = (ev: PointerEvent) => {
      const el = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-page]");
      const over = el?.dataset.page;
      if (!over || over === key) return;
      moved.current = true;
      setPages((prev) => {
        const from = prev.findIndex((p) => p.key === key);
        const to = prev.findIndex((p) => p.key === over);
        if (from < 0 || to < 0) return prev;
        const next = [...prev];
        const [it] = next.splice(from, 1);
        next.splice(to, 0, it);
        return next;
      });
    };
    const up = () => {
      setDragKey(null);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const shift = (i: number, d: number) =>
    setPages((prev) => {
      const j = i + d;
      if (j < 0 || j >= prev.length) return prev;
      const next = [...prev];
      [next[i], next[j]] = [next[j], next[i]];
      return next;
    });

  let n = 0;
  return (
    <ol className="page-grid">
      {pages.map((p, i) => {
        if (!p.deleted) n++;
        const src = files.indexOf(p.path);
        return (
          <li
            key={p.key}
            data-page={p.key}
            className={`page ${p.deleted ? "deleted" : ""} ${dragKey === p.key ? "dragging" : ""} src-${src % 6}`}
            onPointerDown={(e) => onPointerDown(e, p.key)}
            tabIndex={0}
            onKeyDown={(e) => {
              if (e.key === "ArrowLeft") shift(i, -1);
              if (e.key === "ArrowRight") shift(i, 1);
            }}
          >
            <div className="page-img">
              {p.thumb && <img src={p.thumb} alt="" draggable={false} style={{ transform: `rotate(${p.rotate}deg)` }} />}
              {p.deleted && <span className="page-deleted">{t.pdf.deleted}</span>}
            </div>
            <div className="page-bar">
              <span className="meta">{p.deleted ? "–" : n}</span>
              <button
                className="icon tiny"
                title={t.pdf.rotate}
                aria-label={t.pdf.rotate}
                disabled={p.deleted}
                onClick={() => setPages((prev) => prev.map((x) => (x.key === p.key ? { ...x, rotate: (x.rotate + 90) % 360 } : x)))}
              >
                <Icon name="rotate" size={14} />
              </button>
              <button
                className="icon tiny"
                title={p.deleted ? t.pdf.restorePage : t.pdf.deletePage}
                aria-label={p.deleted ? t.pdf.restorePage : t.pdf.deletePage}
                onClick={() => setPages((prev) => prev.map((x) => (x.key === p.key ? { ...x, deleted: !x.deleted } : x)))}
              >
                <Icon name={p.deleted ? "undo" : "trash"} size={14} />
              </button>
            </div>
          </li>
        );
      })}
    </ol>
  );
}
