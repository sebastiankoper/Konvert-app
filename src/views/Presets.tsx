import { useState } from "react";
import { api, newId } from "../api";
import { useApp } from "../context";
import { useT, type Strings } from "../i18n";
import { CATEGORIES, PRESET_TARGETS, cleanOptions, formatTime } from "../labels";
import { OptionsEditor } from "../OptionsEditor";
import type { Category, Preset, Quality } from "../types";
import { Check, Icon, PageHead } from "../ui";

function pills(t: Strings, p: Preset): string[] {
  const o = p.options;
  const r: string[] = [];
  if (o.maxSide) r.push(`${o.maxSide} px`);
  if (o.scalePercent) r.push(`${o.scalePercent}%`);
  if (o.height) r.push(`${o.height}p`);
  if (o.maxMb) r.push(t.presets.pills.upTo(`${o.maxMb} MB`));
  if (o.maxKb) r.push(t.presets.pills.upTo(`${o.maxKb} KB`));
  if (o.imageQuality) r.push(`${o.imageQuality}%`);
  if (o.audioKbps) r.push(t.presets.pills.kbps(o.audioKbps));
  if (o.stripMetadata) r.push(t.presets.pills.noGps);
  if (o.pdfa) r.push("PDF/A");
  if (o.grayscale) r.push(t.presets.pills.gray);
  if (o.watermark) r.push(t.presets.pills.watermark);
  if (o.trimStart != null || o.trimEnd != null) r.push(`${t.presets.pills.trim} ${formatTime(o.trimStart ?? 0)}–${formatTime(o.trimEnd) || "…"}`);
  if (p.merge) r.push(t.presets.pills.merge);
  if (p.compress) r.push(t.presets.pills.compress);
  return r;
}

export function PresetsView() {
  const t = useT();
  const app = useApp();
  const { presets, settings } = app;
  const en = settings.language === "en";
  const [editing, setEditing] = useState<Preset | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);

  const save = async (p: Preset) => {
    const exists = presets.some((x) => x.id === p.id);
    await app.savePresets(exists ? presets.map((x) => (x.id === p.id ? p : x)) : [...presets, p]);
    setEditing(null);
  };
  const remove = async (id: string) => {
    await app.savePresets(presets.filter((x) => x.id !== id));
    setConfirmDelete(null);
    if (editing?.id === id) setEditing(null);
  };
  const restore = async () => {
    const defaults = await api.defaultPresets();
    const mine = presets.filter((p) => !p.builtin);
    await app.savePresets([...defaults, ...mine]);
  };
  const fresh = (): Preset => ({
    id: newId("zestaw"),
    name: t.presets.newName,
    nameEn: null,
    icon: "star",
    builtin: false,
    categories: ["image"],
    to: "jpg",
    quality: "medium",
    options: {},
    merge: false,
    compress: null,
  });

  const missingBuiltins = presets.filter((p) => p.builtin).length < 6;

  return (
    <>
      <PageHead title={t.presets.title} sub={t.presets.sub}>
        <button className="btn primary" onClick={() => setEditing(fresh())}>
          <Icon name="plus" size={16} />
          {t.presets.new}
        </button>
      </PageHead>

      {editing && !presets.some((p) => p.id === editing.id) && <PresetEditor preset={editing} onSave={save} onCancel={() => setEditing(null)} />}

      <ul className="preset-grid">
        {presets.map((p) =>
          editing?.id === p.id ? (
            <li key={p.id} className="wide-item">
              <PresetEditor preset={editing} onSave={save} onCancel={() => setEditing(null)} />
            </li>
          ) : (
            <li key={p.id} className="card preset-card">
              <div className="preset-top">
                <span className={`preset-icon ic-${p.icon}`}>
                  <Icon name={p.icon} size={20} />
                </span>
                <div className="grow">
                  <strong>{en ? p.nameEn || p.name : p.name}</strong>
                  <div className="meta">
                    {p.categories.map((c) => t.categories[c]).join(", ")} → {p.to.toUpperCase()}
                  </div>
                </div>
                {!p.builtin && <span className="badge">{t.presets.mine}</span>}
              </div>
              <div className="pills">
                {pills(t, p).map((x) => (
                  <span key={x} className="pill">
                    {x}
                  </span>
                ))}
              </div>
              <div className="preset-actions">
                <button className="btn small primary" onClick={() => app.usePreset(p)}>
                  {t.presets.use}
                </button>
                <button className="btn small" onClick={() => setEditing({ ...p, options: { ...p.options } })}>
                  {t.presets.edit}
                </button>
                <div className="grow" />
                {confirmDelete === p.id ? (
                  <>
                    <span className="meta">{t.presets.deleteConfirm}</span>
                    <button className="btn small danger" onClick={() => remove(p.id)}>
                      {t.common.remove}
                    </button>
                    <button className="btn small" onClick={() => setConfirmDelete(null)}>
                      {t.common.cancel}
                    </button>
                  </>
                ) : (
                  <button className="icon" title={t.common.remove} aria-label={t.common.remove} onClick={() => setConfirmDelete(p.id)}>
                    <Icon name="trash" size={16} />
                  </button>
                )}
              </div>
            </li>
          ),
        )}
      </ul>
      <p className="meta note-plain">{t.presets.note}</p>
      {missingBuiltins && (
        <button className="link" onClick={restore}>
          {t.presets.restoreDefaults}
        </button>
      )}
    </>
  );
}

function PresetEditor({ preset, onSave, onCancel }: { preset: Preset; onSave: (p: Preset) => void; onCancel: () => void }) {
  const t = useT();
  const [p, setP] = useState(preset);
  const set = (patch: Partial<Preset>) => setP((x) => ({ ...x, ...patch }));
  const first = p.categories[0] ?? null;
  const targets = [...new Set(p.categories.flatMap((c) => PRESET_TARGETS[c]))];
  const pdfOnly = p.categories.length === 1 && p.categories[0] === "pdf" && p.to === "pdf";

  const toggleCat = (c: Category, on: boolean) => {
    const cats = on ? [...p.categories, c] : p.categories.filter((x) => x !== c);
    const tg = [...new Set(cats.flatMap((x) => PRESET_TARGETS[x]))];
    set({ categories: cats, to: tg.includes(p.to) ? p.to : (tg[0] ?? p.to) });
  };

  return (
    <section className="card panel preset-editor">
      <div className="opts">
        <div className="field">
          <label htmlFor="pe-name">{t.presets.name}</label>
          <input id="pe-name" className="inp" value={p.name} onChange={(e) => set({ name: e.target.value, nameEn: p.builtin ? p.nameEn : null })} />
        </div>
        <div className="field">
          <label htmlFor="pe-to">{t.presets.target}</label>
          <select id="pe-to" className="inp" value={p.to} onChange={(e) => set({ to: e.target.value, options: {} })}>
            {targets.map((f) => (
              <option key={f} value={f}>
                {f.toUpperCase()}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor="pe-q">{t.quality.label}</label>
          <select id="pe-q" className="inp" value={p.quality} onChange={(e) => set({ quality: e.target.value as Quality })}>
            <option value="low">{t.quality.low}</option>
            <option value="medium">{t.quality.medium}</option>
            <option value="high">{t.quality.high}</option>
          </select>
        </div>
        <div className="field wide">
          <span className="field-label">{t.presets.forFiles}</span>
          <div className="cat-checks">
            {CATEGORIES.map((c) => (
              <label key={c} className={`cat-check ${p.categories.includes(c) ? "on" : ""}`}>
                <input type="checkbox" checked={p.categories.includes(c)} onChange={(e) => toggleCat(c, e.target.checked)} />
                {t.categories[c]}
              </label>
            ))}
          </div>
        </div>
      </div>
      <OptionsEditor from={first} to={p.to} value={p.options} onChange={(options) => set({ options })} idPrefix="pe" />
      {pdfOnly && (
        <div className="checks">
          <Check checked={p.merge} onChange={(v) => set({ merge: v })} label={t.presets.merge} />
          {p.merge && <Check checked={p.compress != null} onChange={(v) => set({ compress: v ? "medium" : null })} label={t.presets.compress} />}
        </div>
      )}
      <div className="panel-foot">
        <div className="grow" />
        <button className="btn" onClick={onCancel}>
          {t.common.cancel}
        </button>
        <button className="btn primary" disabled={!p.name.trim() || !p.categories.length} onClick={() => onSave({ ...p, name: p.name.trim(), options: cleanOptions(p.options) })}>
          {t.common.save}
        </button>
      </div>
    </section>
  );
}
