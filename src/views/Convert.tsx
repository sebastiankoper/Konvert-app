import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type Ref } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, newId } from "../api";
import { useApp } from "../context";
import { useT } from "../i18n";
import { CATEGORIES, cleanOptions, defaultTarget, formatSize, shortPath, statusLabel, targetLabel } from "../labels";
import { OptionsEditor, optionsKind } from "../OptionsEditor";
import type { Category, JobRequest, Preset, Quality, QueueItem, TargetOption, ToolJob } from "../types";
import { DropArea, Icon, PageHead, Progress, Tile } from "../ui";

export interface ViewHandle {
  addPaths: (paths: string[]) => void;
}

const isActive = (i: Pick<QueueItem, "status">) => i.status === "queued" || i.status === "running";

export function ConvertView({ handle, preset: incoming }: { handle: Ref<ViewHandle>; preset: { p: Preset; n: number } | null }) {
  const t = useT();
  const app = useApp();
  const { settings, presets, jobs } = app;
  const lang = settings.language;
  const [raw, setRaw] = useState<QueueItem[]>([]);
  const [quality, setQuality] = useState<Quality>("medium");
  const [outputDir, setOutputDir] = useState<string | null>(null);
  const [presetId, setPresetId] = useState("");
  const [open_, setOpen] = useState<string | null>(null);
  const rawRef = useRef(raw);
  rawRef.current = raw;
  const presetIdRef = useRef(presetId);
  presetIdRef.current = presetId;

  // stan zadań pochodzi ze wspólnego magazynu aktualizacji
  const items = useMemo(
    () =>
      raw.map((i) => {
        const u = i.jobId ? jobs[i.jobId] : undefined;
        if (!u) return i;
        return {
          ...i,
          status: u.status,
          progress: u.progress,
          output: u.output ?? i.output,
          error: u.error,
          engine: u.engine ?? i.engine,
        };
      }),
    [raw, jobs],
  );

  const bundledBuild = app.engines.some((e) => e.bundled);
  const preset = presets.find((p) => p.id === presetId) ?? null;

  const applyPreset = useCallback((p: Preset | null, list: QueueItem[]): QueueItem[] =>
    list.map((i) => {
      if (isActive(i)) return i;
      if (!p) return i.preset ? { ...i, preset: null, options: {}, target: defaultTarget(i.category, i.ext, i.targets) } : i;
      const fits = p.categories.includes(i.category as Category) && i.targets.some((x) => x.format === p.to && x.available);
      if (!fits) return i;
      return { ...i, target: p.to, options: { ...p.options }, preset: p.id, status: i.status === "done" ? "idle" : i.status };
    }), []);

  const addPaths = useCallback(
    async (paths: string[]) => {
      const known = new Set(rawRef.current.map((i) => i.path));
      const fresh = [...new Set(paths)].filter((p) => !known.has(p));
      if (!fresh.length) return;
      const infos = await api.inspectFiles(fresh);
      const added = infos.map<QueueItem>((f) => ({
        ...f,
        key: newId("f"),
        target: defaultTarget(f.category, f.ext, f.targets),
        options: {},
        preset: null,
        status: "idle",
        progress: null,
        jobId: null,
        output: null,
        error: null,
        engine: null,
      }));
      const p = presets.find((x) => x.id === presetIdRef.current) ?? null;
      setRaw((prev) => [...prev, ...(p ? applyPreset(p, added) : added)]);
    },
    [presets, applyPreset],
  );
  useImperativeHandle(handle, () => ({ addPaths }), [addPaths]);

  const choosePreset = (id: string) => {
    presetIdRef.current = id;
    setPresetId(id);
    const p = presets.find((x) => x.id === id) ?? null;
    setRaw((prev) => applyPreset(p, prev));
  };

  // zestaw wybrany w widoku „Zestawy”
  useEffect(() => {
    if (incoming) {
      presetIdRef.current = incoming.p.id;
      setPresetId(incoming.p.id);
      setRaw((prev) => applyPreset(incoming.p, prev));
    }
  }, [incoming, applyPreset]);

  const pickFiles = async () => {
    const sel = await open({ multiple: true, directory: false, title: t.common.chooseFiles });
    if (sel) addPaths(Array.isArray(sel) ? sel : [sel]);
  };
  const pickOutputDir = async () => {
    const sel = await open({ directory: true, title: t.common.folderPick });
    if (typeof sel === "string") setOutputDir(sel);
  };

  const patch = (key: string, p: Partial<QueueItem>) => setRaw((prev) => prev.map((i) => (i.key === key ? { ...i, ...p } : i)));

  const isAvailable = (i: QueueItem) => i.targets.some((x) => x.format === i.target && x.available);
  const ready = items.filter((i) => !isActive(i) && i.status !== "done" && i.target && isAvailable(i));
  const outDir = outputDir ?? settings.outputDir;

  const convert = async (only?: QueueItem[]) => {
    const batch = only ?? ready;
    if (!batch.length) return;
    const ids = new Map<string, string>();
    // zestaw „połącz w jeden”: wszystkie PDF z tym zestawem jako jedno zadanie
    const mergePresets = new Map(presets.filter((p) => p.merge).map((p) => [p.id, p]));
    const mergeGroups = new Map<string, QueueItem[]>();
    const singles: QueueItem[] = [];
    for (const i of batch) {
      if (i.preset && mergePresets.has(i.preset) && i.category === "pdf" && i.target === "pdf") {
        const g = mergeGroups.get(i.preset) ?? [];
        g.push(i);
        mergeGroups.set(i.preset, g);
      } else singles.push(i);
    }
    for (const i of singles) ids.set(i.key, newId("job"));
    const tools: ToolJob[] = [];
    for (const [pid, group] of mergeGroups) {
      const id = newId("merge");
      group.forEach((i) => ids.set(i.key, id));
      tools.push({
        id,
        outputDir: outDir,
        tool: {
          kind: "pdfCompose",
          pages: group.map((i) => ({ path: i.path, page: 0, rotate: 0 })),
          compress: mergePresets.get(pid)!.compress,
          password: null,
        },
      });
    }
    app.markQueued([...new Set(ids.values())]);
    setRaw((prev) =>
      prev.map((i) => (ids.has(i.key) ? { ...i, jobId: ids.get(i.key)!, status: "queued", progress: 0, error: null, output: null } : i)),
    );
    const jobsReq: JobRequest[] = singles.map((i) => ({
      id: ids.get(i.key)!,
      input: i.path,
      to: i.target!,
      quality,
      outputDir: outDir,
      options: cleanOptions(i.options),
    }));
    if (jobsReq.length) await api.startJobs(jobsReq);
    if (tools.length) await api.startTools(tools);
  };

  const remove = (key: string) => setRaw((prev) => prev.filter((i) => i.key !== key));
  const clearFinished = () => setRaw((prev) => prev.filter((i) => !items.find((x) => x.key === i.key && !isActive(x) && x.status !== "idle")));

  const bulkOptions = useMemo(() => {
    const m = new Map<string, TargetOption>();
    for (const i of items) {
      if (isActive(i)) continue;
      for (const x of i.targets) if (x.available && x.format !== i.ext && !m.has(x.format)) m.set(x.format, x);
    }
    return groupByCategory([...m.values()]);
  }, [items]);

  const applyBulk = (format: string) =>
    setRaw((prev) =>
      prev.map((i) =>
        !isActive(i) && i.targets.some((x) => x.format === format && x.available)
          ? { ...i, target: format, preset: null, status: i.status === "done" ? "idle" : i.status }
          : i,
      ),
    );

  const usablePresets = presets.filter((p) => !items.length || items.some((i) => p.categories.includes(i.category as Category)));
  const merging = preset?.merge && items.some((i) => i.preset === preset.id && i.category === "pdf");

  const saveAsPreset = async (i: QueueItem, name: string) => {
    const p: Preset = {
      id: newId("zestaw"),
      name,
      nameEn: null,
      icon: "star",
      builtin: false,
      categories: [i.category as Category],
      to: i.target!,
      quality,
      options: cleanOptions(i.options),
      merge: false,
      compress: null,
    };
    await app.savePresets([...presets, p]);
    setPresetId(p.id);
    patch(i.key, { preset: p.id });
  };

  return (
    <>
      <PageHead title={t.convert.title} sub={t.convert.sub}>
        {items.length > 0 && (
          <button className="btn" onClick={pickFiles}>
            <Icon name="plus" size={16} />
            {t.common.addFiles}
          </button>
        )}
      </PageHead>

      {items.length === 0 ? (
        <>
          <DropArea text={t.convert.dropTitle} onPick={pickFiles} button={t.common.chooseFiles} />
          <ul className="formats-strip">
            {CATEGORIES.map((c) => (
              <li key={c} className={`cat-${c}`}>
                {t.categories[c]}
              </li>
            ))}
          </ul>
          {presets.length > 0 && (
            <div className="toolbar">
              <span className="lbl">{t.convert.preset}</span>
              <PresetSelect value={presetId} presets={presets} onChange={choosePreset} />
              {preset && <span className="meta">{preset.to.toUpperCase()}</span>}
            </div>
          )}
        </>
      ) : (
        <>
          <div className="toolbar">
            <label className="lbl-field">
              <span className="lbl">{t.convert.preset}</span>
              <PresetSelect value={presetId} presets={usablePresets} onChange={choosePreset} />
            </label>
            <label className="lbl-field">
              <span className="lbl">{t.convert.allTo}</span>
              <select className="inp sel" value="" onChange={(e) => e.target.value && applyBulk(e.target.value)}>
                <option value="">{t.convert.choose}</option>
                {bulkOptions.map(([cat, opts]) => (
                  <optgroup key={cat} label={t.categories[cat]}>
                    {opts.map((x) => (
                      <option key={x.format} value={x.format}>
                        {x.format.toUpperCase()}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </select>
            </label>
            <label className="lbl-field">
              <span className="lbl">{t.quality.label}</span>
              <select className="inp sel" value={quality} onChange={(e) => setQuality(e.target.value as Quality)}>
                <option value="low">{t.quality.low}</option>
                <option value="medium">{t.quality.medium}</option>
                <option value="high">{t.quality.high}</option>
              </select>
            </label>
            <div className="outdir">
              <span className="lbl">{t.common.saveIn}</span>
              <button className="link" onClick={pickOutputDir} title={outDir ?? undefined}>
                {outDir ? shortPath(outDir) : t.common.nextToOriginal}
              </button>
              {outputDir && (
                <button className="link muted" onClick={() => setOutputDir(null)}>
                  ({t.common.reset})
                </button>
              )}
            </div>
            <div className="grow" />
            {items.some((i) => !isActive(i) && i.status !== "idle") && (
              <button className="btn" onClick={clearFinished}>
                {t.convert.clearFinished}
              </button>
            )}
            <button className="btn primary" onClick={() => convert()} disabled={!ready.length}>
              {t.convert.convert(ready.length)}
            </button>
          </div>
          {merging && <p className="note">{t.convert.mergeNote}</p>}

          <ul className="card queue">
            {items.map((i) => (
              <QueueRow
                key={i.key}
                item={i}
                lang={lang}
                expanded={open_ === i.key}
                presetName={presetLabel(presets.find((p) => p.id === i.preset), lang)}
                hideUnavailable={bundledBuild}
                onToggle={() => setOpen((k) => (k === i.key ? null : i.key))}
                onTarget={(target) => patch(i.key, { target, options: {}, preset: null, status: i.status === "done" ? "idle" : i.status })}
                onOptions={(options) => patch(i.key, { options, preset: null, status: i.status === "done" ? "idle" : i.status })}
                onRemove={() => remove(i.key)}
                onCancel={() => i.jobId && api.cancelJob(i.jobId)}
                onRetry={() => convert([i])}
                onSavePreset={(name) => saveAsPreset(i, name)}
              />
            ))}
          </ul>
        </>
      )}
    </>
  );
}

function presetLabel(p: Preset | undefined, lang: "pl" | "en"): string | null {
  if (!p) return null;
  return lang === "en" ? p.nameEn || p.name : p.name;
}

function PresetSelect({ value, presets, onChange }: { value: string; presets: Preset[]; onChange: (id: string) => void }) {
  const t = useT();
  const { settings } = useApp();
  return (
    <select className={`inp sel preset-sel ${value ? "chosen" : ""}`} value={value} onChange={(e) => onChange(e.target.value)}>
      <option value="">{t.convert.noPreset}</option>
      {presets.map((p) => (
        <option key={p.id} value={p.id}>
          {presetLabel(p, settings.language)}
        </option>
      ))}
    </select>
  );
}

function groupByCategory(targets: TargetOption[]): [Category, TargetOption[]][] {
  const m = new Map<Category, TargetOption[]>();
  for (const x of targets) {
    if (!m.has(x.category)) m.set(x.category, []);
    m.get(x.category)!.push(x);
  }
  return [...m.entries()];
}

function QueueRow({
  item,
  lang,
  expanded,
  presetName,
  hideUnavailable,
  onToggle,
  onTarget,
  onOptions,
  onRemove,
  onCancel,
  onRetry,
  onSavePreset,
}: {
  item: QueueItem;
  lang: "pl" | "en";
  expanded: boolean;
  presetName: string | null;
  hideUnavailable: boolean;
  onToggle: () => void;
  onTarget: (t: string) => void;
  onOptions: (o: QueueItem["options"]) => void;
  onRemove: () => void;
  onCancel: () => void;
  onRetry: () => void;
  onSavePreset: (name: string) => void;
}) {
  const t = useT();
  const active = isActive(item);
  const [naming, setNaming] = useState<string | null>(null);
  const shown = item.targets.filter((x) => x.available || !hideUnavailable);
  // ten sam format na końcu listy, jako osobna grupa
  const groups = groupByCategory(shown.filter((x) => x.format !== item.ext));
  const same = shown.find((x) => x.format === item.ext);
  const hasOpts = optionsKind(item.category, item.target) !== "none";
  const optCount = Object.values(item.options).filter((v) => v !== null && v !== undefined && v !== false && v !== "").length;

  return (
    <li className={`row-wrap status-${item.status}`}>
      <div className="row">
        <Tile ext={item.ext} category={item.category} />
        <div className="file-main">
          <div className="name" title={item.path}>
            {item.name}
          </div>
          <div className="meta">
            <span>{formatSize(item.size, lang)}</span>
            {presetName && <span className="chip small">{presetName}</span>}
            {item.engine && <span>{t.common.via(item.engine)}</span>}
          </div>
        </div>
        <span className="arrow" aria-hidden="true">
          <Icon name="arrow" size={16} />
        </span>
        {item.targets.length === 0 ? (
          <span className="meta target-none">{t.convert.unsupported}</span>
        ) : (
          <select className="inp sel" value={item.target ?? ""} disabled={active} onChange={(e) => onTarget(e.target.value)} aria-label={item.name}>
            {!item.target && <option value="">{t.convert.choose}</option>}
            {groups.map(([cat, opts]) => (
              <optgroup key={cat} label={t.categories[cat]}>
                {opts.map((x) => (
                  <option key={x.format} value={x.format} disabled={!x.available}>
                    {targetLabel(t, item.category, item.ext, x.format)} {x.available ? "" : `(${t.convert.needs(x.engineName)})`}
                  </option>
                ))}
              </optgroup>
            ))}
            {same && (
              <optgroup label="—">
                <option value={same.format} disabled={!same.available}>
                  {targetLabel(t, item.category, item.ext, same.format)}
                </option>
              </optgroup>
            )}
          </select>
        )}
        {hasOpts ? (
          <button className={`btn small ${expanded ? "soft" : ""}`} onClick={onToggle} disabled={active} aria-expanded={expanded}>
            {t.convert.settings}
            {optCount > 0 && <span className="count">{optCount}</span>}
            <Icon name={expanded ? "up" : "down"} size={14} />
          </button>
        ) : (
          <span className="btn-placeholder" />
        )}
        <div className="file-status">
          {active ? (
            <>
              <Progress value={item.progress} running={item.status === "running"} />
              <span className="meta">{statusLabel(t, item)}</span>
            </>
          ) : item.status !== "idle" ? (
            <span className={`meta st-${item.status}`}>
              {statusLabel(t, item)}
              {item.status === "done" && " ✓"}
            </span>
          ) : null}
        </div>
        <div className="file-actions">
          {item.status === "done" && item.output && (
            <button className="btn small" onClick={() => revealItemInDir(item.output!)}>
              {t.common.show}
            </button>
          )}
          {(item.status === "error" || item.status === "cancelled") && (
            <button className="btn small" onClick={onRetry}>
              {t.common.retry}
            </button>
          )}
          {active ? (
            <button className="icon" onClick={onCancel} title={t.common.cancel} aria-label={t.common.cancel}>
              <Icon name="close" size={16} />
            </button>
          ) : (
            <button className="icon" onClick={onRemove} title={t.common.remove} aria-label={t.common.remove}>
              <Icon name="close" size={16} />
            </button>
          )}
        </div>
      </div>
      {item.status === "error" && <pre className="error row-error">{item.error}</pre>}
      {expanded && hasOpts && (
        <div className="row-opts">
          <OptionsEditor from={item.category} to={item.target} value={item.options} onChange={onOptions} idPrefix={item.key} />
          <div className="meta opts-foot">
            <span>{t.convert.estimated}</span>
            {naming === null ? (
              <button className="link" onClick={() => setNaming(t.presets.newName)}>
                {t.convert.saveAsPreset}
              </button>
            ) : (
              <span className="inline-form">
                <input className="inp" aria-label={t.convert.presetName} value={naming} autoFocus onChange={(e) => setNaming(e.target.value)} onKeyDown={(e) => e.key === "Enter" && naming.trim() && (onSavePreset(naming.trim()), setNaming(null))} />
                <button className="btn small primary" disabled={!naming.trim()} onClick={() => (onSavePreset(naming.trim()), setNaming(null))}>
                  {t.common.save}
                </button>
                <button className="btn small" onClick={() => setNaming(null)}>
                  {t.common.cancel}
                </button>
              </span>
            )}
          </div>
        </div>
      )}
    </li>
  );
}
