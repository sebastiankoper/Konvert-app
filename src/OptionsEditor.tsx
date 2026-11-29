import { useEffect, useState } from "react";
import type { Category, Options } from "./types";
import { useT } from "./i18n";
import { formatTime, parseTime } from "./labels";
import { Check } from "./ui";

const VIDEO_OUT = new Set(["mp4", "webm", "mkv", "mov", "avi", "m4v", "gif"]);
const AUDIO_OUT = new Set(["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "wma"]);
const IMAGE_OUT = new Set(["jpg", "jpeg", "png", "webp", "avif", "heic", "gif", "tiff", "bmp", "ico", "jxl"]);
const SIZE_LIMITED = new Set(["jpg", "jpeg", "webp"]);

type Kind = "video" | "audio" | "frames" | "image" | "pdfImages" | "toPdf" | "none";

export function optionsKind(from: Category | null, to: string | null): Kind {
  if (!from || !to) return "none";
  if (from === "video" && VIDEO_OUT.has(to)) return "video";
  if ((from === "video" || from === "audio") && AUDIO_OUT.has(to)) return "audio";
  if (from === "video" && (to === "jpg" || to === "png")) return "frames";
  if (from === "image" && IMAGE_OUT.has(to)) return "image";
  if (from === "pdf" && IMAGE_OUT.has(to)) return "pdfImages";
  if (to === "pdf" && ["document", "image", "pdf", "spreadsheet", "presentation", "markup"].includes(from)) return "toPdf";
  return "none";
}

const num = (s: string): number | null => {
  const v = Number(s.replace(",", "."));
  return s.trim() && isFinite(v) && v > 0 ? v : null;
};

/** Pole czasu: zapisuje dopiero poprawną wartość, żeby dało się spokojnie pisać. */
function TimeInput({ id, value, onChange, placeholder }: { id: string; value: number | null | undefined; onChange: (v: number | null) => void; placeholder: string }) {
  const [text, setText] = useState(formatTime(value));
  useEffect(() => setText(formatTime(value)), [value]);
  const bad = text.trim() !== "" && parseTime(text) === null;
  return (
    <input
      id={id}
      className={`inp ${bad ? "bad" : ""}`}
      value={text}
      placeholder={placeholder}
      onChange={(e) => {
        setText(e.target.value);
        const v = parseTime(e.target.value);
        if (v !== null || e.target.value.trim() === "") onChange(v);
      }}
      onBlur={() => setText(formatTime(value))}
    />
  );
}

function NumInput({ id, value, onChange, placeholder }: { id: string; value: number | null | undefined; onChange: (v: number | null) => void; placeholder?: string }) {
  const [text, setText] = useState(value != null ? String(value) : "");
  useEffect(() => setText(value != null ? String(value) : ""), [value]);
  return (
    <input
      id={id}
      className="inp"
      inputMode="decimal"
      value={text}
      placeholder={placeholder}
      onChange={(e) => {
        setText(e.target.value);
        onChange(num(e.target.value));
      }}
    />
  );
}

/** Szczegółowe ustawienia zależne od rodzaju pliku i formatu docelowego. */
export function OptionsEditor({
  from,
  to,
  value,
  onChange,
  idPrefix,
}: {
  from: Category | null;
  to: string | null;
  value: Options;
  onChange: (o: Options) => void;
  idPrefix: string;
}) {
  const t = useT();
  const o = t.options;
  const kind = optionsKind(from, to);
  const set = (patch: Partial<Options>) => onChange({ ...value, ...patch });
  const id = (s: string) => `${idPrefix}-${s}`;

  const heights = [2160, 1440, 1080, 720, 480, 360];
  const heightLabel = (h: number) => (h === 2160 ? "2160p (4K)" : h === 1080 ? "1080p (Full HD)" : h === 720 ? "720p (HD)" : `${h}p`);

  const resolution = (
    <div className="field">
      <label htmlFor={id("h")}>{o.resolution}</label>
      <select id={id("h")} className="inp" value={value.height ?? ""} onChange={(e) => set({ height: e.target.value ? Number(e.target.value) : null })}>
        <option value="">{o.original}</option>
        {heights.map((h) => (
          <option key={h} value={h}>
            {heightLabel(h)}
          </option>
        ))}
      </select>
    </div>
  );
  const trim = (
    <>
      <div className="field">
        <label htmlFor={id("ts")}>{o.trimFrom}</label>
        <TimeInput id={id("ts")} value={value.trimStart} onChange={(v) => set({ trimStart: v })} placeholder="0:00" />
      </div>
      <div className="field">
        <label htmlFor={id("te")}>{o.trimTo}</label>
        <TimeInput id={id("te")} value={value.trimEnd} onChange={(v) => set({ trimEnd: v })} placeholder={o.trimHint} />
      </div>
    </>
  );
  const maxMb = (
    <div className="field">
      <label htmlFor={id("mb")}>{o.maxMb}</label>
      <NumInput id={id("mb")} value={value.maxMb} onChange={(v) => set({ maxMb: v })} placeholder={o.noLimit} />
    </div>
  );
  const grayscale = (hint?: string) => <Check checked={!!value.grayscale} onChange={(v) => set({ grayscale: v })} label={o.grayscale} hint={hint} />;

  switch (kind) {
    case "video":
      return (
        <div className="opts">
          {resolution}
          {trim}
          {maxMb}
        </div>
      );
    case "audio":
      return (
        <div className="opts">
          <div className="field">
            <label htmlFor={id("kb")}>{o.audioKbps}</label>
            <select id={id("kb")} className="inp" value={value.audioKbps ?? ""} onChange={(e) => set({ audioKbps: e.target.value ? Number(e.target.value) : null })}>
              <option value="">{o.kbpsDefault}</option>
              {[96, 128, 160, 192, 256, 320].map((k) => (
                <option key={k} value={k}>
                  {k} kb/s
                </option>
              ))}
            </select>
          </div>
          {trim}
        </div>
      );
    case "frames":
      return (
        <div className="opts">
          <div className="field">
            <label htmlFor={id("fe")}>{o.frameEvery}</label>
            <NumInput id={id("fe")} value={value.frameEvery} onChange={(v) => set({ frameEvery: v })} placeholder="1" />
          </div>
          {resolution}
          {trim}
        </div>
      );
    case "image": {
      const mode = value.scalePercent ? "percent" : "side";
      return (
        <div className="opts">
          <div className="field size-field">
            <label htmlFor={id("sz")}>{o.size}</label>
            <div className="pair">
              <select
                className="inp"
                aria-label={o.size}
                value={mode}
                onChange={(e) => set(e.target.value === "percent" ? { scalePercent: 50, maxSide: null } : { scalePercent: null })}
              >
                <option value="side">{o.longSide}</option>
                <option value="percent">{o.percent}</option>
              </select>
              {mode === "side" ? (
                <select id={id("sz")} className="inp" value={value.maxSide ?? ""} onChange={(e) => set({ maxSide: e.target.value ? Number(e.target.value) : null })}>
                  <option value="">{o.original}</option>
                  {[3840, 2560, 1920, 1600, 1280, 1024, 800, 640].map((s) => (
                    <option key={s} value={s}>
                      {s} px
                    </option>
                  ))}
                </select>
              ) : (
                <select id={id("sz")} className="inp" value={value.scalePercent ?? 50} onChange={(e) => set({ scalePercent: Number(e.target.value) })}>
                  {[75, 50, 33, 25].map((p) => (
                    <option key={p} value={p}>
                      {p}%
                    </option>
                  ))}
                </select>
              )}
            </div>
          </div>
          {to && SIZE_LIMITED.has(to) && (
            <>
              <div className="field">
                <label htmlFor={id("q")}>{o.imageQuality}</label>
                <select id={id("q")} className="inp" value={value.imageQuality ?? ""} onChange={(e) => set({ imageQuality: e.target.value ? Number(e.target.value) : null })}>
                  <option value="">{o.kbpsDefault}</option>
                  {[95, 90, 85, 80, 70, 60].map((q) => (
                    <option key={q} value={q}>
                      {q}%
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor={id("kbm")}>{o.maxKb}</label>
                <select id={id("kbm")} className="inp" value={value.maxKb ?? ""} onChange={(e) => set({ maxKb: e.target.value ? Number(e.target.value) : null })}>
                  <option value="">{o.noLimit}</option>
                  {[100, 200, 300, 500, 1000, 2000].map((k) => (
                    <option key={k} value={k}>
                      {k >= 1000 ? `${k / 1000} MB` : `${k} KB`}
                    </option>
                  ))}
                </select>
              </div>
            </>
          )}
          <div className="wide checks">
            <Check checked={!!value.stripMetadata} onChange={(v) => set({ stripMetadata: v })} label={o.stripMeta} hint={o.stripMetaHint} />
            <Check checked={value.watermark != null} onChange={(v) => set({ watermark: v ? "© " : null })} label={o.watermark} hint={o.watermarkHint} />
            {grayscale()}
          </div>
          {value.watermark != null && (
            <div className="field wide">
              <label htmlFor={id("wm")}>{o.watermarkText}</label>
              <input id={id("wm")} className="inp" value={value.watermark} onChange={(e) => set({ watermark: e.target.value })} />
            </div>
          )}
        </div>
      );
    }
    case "pdfImages":
      return (
        <div className="opts">
          <div className="field">
            <label htmlFor={id("pg")}>{o.pages}</label>
            <input id={id("pg")} className="inp" value={value.pages ?? ""} placeholder={o.pagesHint} onChange={(e) => set({ pages: e.target.value || null })} />
          </div>
          <div className="field">
            <label htmlFor={id("dpi")}>{o.dpi}</label>
            <select id={id("dpi")} className="inp" value={value.dpi ?? ""} onChange={(e) => set({ dpi: e.target.value ? Number(e.target.value) : null })}>
              <option value="">{o.kbpsDefault}</option>
              {[72, 150, 200, 300, 600].map((d) => (
                <option key={d} value={d}>
                  {d}
                </option>
              ))}
            </select>
          </div>
          <div className="wide checks">{grayscale()}</div>
        </div>
      );
    case "toPdf":
      return (
        <div className="opts">
          {maxMb}
          <div className="wide checks">
            <Check checked={!!value.pdfa} onChange={(v) => set({ pdfa: v })} label={o.pdfa} hint={o.pdfaHint} />
            {grayscale(o.grayscaleHint)}
          </div>
        </div>
      );
    case "none":
      return <p className="meta opts-none">{o.nothing}</p>;
  }
}
