import type { ReactNode } from "react";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import type { JobUpdate } from "./types";
import { useT } from "./i18n";
import { baseName } from "./labels";

const PATHS: Record<string, ReactNode> = {
  convert: <path d="M4 7h13l-3-3M20 17H7l3 3" />,
  pdf: (
    <>
      <path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z" />
      <path d="M14 3v6h6M8 14h8M8 18h5" />
    </>
  ),
  ocr: <path d="M4 8V5a1 1 0 0 1 1-1h3M16 4h3a1 1 0 0 1 1 1v3M20 16v3a1 1 0 0 1-1 1h-3M8 20H5a1 1 0 0 1-1-1v-3M8 9h8M8 12h8M8 15h5" />,
  photos: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <circle cx="9" cy="10" r="2" />
      <path d="m21 16-5-5-9 9" />
    </>
  ),
  photo: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <circle cx="9" cy="10" r="2" />
      <path d="m21 16-5-5-9 9" />
    </>
  ),
  presets: <path d="M12 3 3 8l9 5 9-5zM3 13l9 5 9-5" />,
  settings: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
    </>
  ),
  video: (
    <>
      <rect x="3" y="5" width="13" height="14" rx="2" />
      <path d="m16 10 5-3v10l-5-3" />
    </>
  ),
  document: (
    <>
      <path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z" />
      <path d="M14 3v6h6" />
    </>
  ),
  music: (
    <>
      <path d="M9 18V5l11-2v13" />
      <circle cx="6" cy="18" r="3" />
      <circle cx="17" cy="16" r="3" />
    </>
  ),
  book: <path d="M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2zM4 21V5M8 7h7" />,
  invoice: (
    <>
      <path d="M6 3h12v18l-3-2-3 2-3-2-3 2z" />
      <path d="M9 8h6M9 12h6M9 16h3" />
    </>
  ),
  star: <path d="m12 3 2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1L3.2 9.5l6.1-.9z" />,
  merge: <path d="M6 3v6a6 6 0 0 0 6 6h6M15 12l3 3-3 3M6 21v-4" />,
  split: <path d="M12 3v6M12 9l-6 6v6M12 9l6 6v6" />,
  compress: <path d="M4 14h6v6M20 10h-6V4M14 10l7-7M3 21l7-7" />,
  pages: (
    <>
      <rect x="4" y="3" width="12" height="15" rx="2" />
      <path d="M8 21h10a2 2 0 0 0 2-2V7" />
    </>
  ),
  lock: (
    <>
      <rect x="4" y="11" width="16" height="10" rx="2" />
      <path d="M8 11V7a4 4 0 0 1 8 0v4" />
    </>
  ),
  stamp: <path d="M9 3h6l-1 8h-4zM5 15h14v3H5zM4 21h16" />,
  rotate: <path d="M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7" />,
  trash: <path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3" />,
  undo: <path d="M9 14 4 9l5-5M4 9h11a5 5 0 0 1 0 10h-3" />,
  close: <path d="M6 6l12 12M18 6 6 18" />,
  check: <path d="m5 12 5 5 9-10" />,
  plus: <path d="M12 5v14M5 12h14" />,
  down: <path d="m6 9 6 6 6-6" />,
  up: <path d="m6 15 6-6 6 6" />,
  folder: <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />,
  drop: <path d="M12 4v11m-5-5 5 5 5-5M5 20h14" />,
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />
    </>
  ),
  moon: <path d="M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z" />,
  monitor: (
    <>
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M8 20h8M12 16v4" />
    </>
  ),
  arrow: <path d="M4 12h15m-6-6 6 6-6 6" />,
  left: <path d="m15 6-6 6 6 6" />,
  right: <path d="m9 6 6 6-6 6" />,
};

export function Icon({ name, size = 18 }: { name: string; size?: number }) {
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className="icon-svg"
    >
      {PATHS[name] ?? PATHS.star}
    </svg>
  );
}

export function Logo({ size = 30 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 100 100" aria-hidden="true">
      <defs>
        <linearGradient id="konvert-logo-bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#4F52D9" />
          <stop offset="1" stopColor="#8257FF" />
        </linearGradient>
      </defs>
      <rect width="100" height="100" rx="23" fill="url(#konvert-logo-bg)" />
      <g transform="rotate(10 51 50)">
        <path d="M28 16H60L74 30V84H28Z" fill="#fff" />
        <path d="M60 16V30H74Z" fill="#C9CAFF" />
        <path
          d="M37.2 48H63.9M57.2 42l6.7 6-6.7 6M63.9 62.9H37.2M43.9 56.9l-6.7 6 6.7 6"
          fill="none"
          stroke="#4F52D9"
          strokeWidth="6"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </g>
    </svg>
  );
}

export function Tile({ ext, category }: { ext: string; category: string | null }) {
  return (
    <div className={`tile cat-${category ?? "unknown"}`} aria-hidden="true">
      {ext ? ext.toUpperCase().slice(0, 4) : "?"}
    </div>
  );
}

export function Progress({ value, running }: { value: number | null; running: boolean }) {
  const pct = value != null ? Math.round(value * 100) : null;
  const indeterminate = running && (pct === null || pct === 0);
  return (
    <div className={`progress ${indeterminate ? "indeterminate" : ""}`}>
      <div style={{ width: `${pct ?? 0}%` }} />
    </div>
  );
}

export function PageHead({ title, sub, children }: { title: string; sub: string; children?: ReactNode }) {
  return (
    <div className="head">
      <div className="grow">
        <h1>{title}</h1>
        <p className="sub">{sub}</p>
      </div>
      {children}
    </div>
  );
}

/** Pole do upuszczania i wyboru plików, gdy widok jest pusty. */
export function DropArea({ text, onPick, button }: { text: string; onPick: () => void; button: string }) {
  const t = useT();
  return (
    <section
      className="dropzone"
      onClick={onPick}
      role="button"
      tabIndex={0}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && onPick()}
    >
      <div className="drop-icon">
        <Icon name="drop" size={24} />
      </div>
      <div className="drop-text">
        <strong>{text}</strong>
        <span>{t.common.orClick}</span>
      </div>
      <span className="btn">{button}</span>
    </section>
  );
}

export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: [T, string][];
  onChange: (v: T) => void;
  label?: string;
}) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map(([v, l]) => (
        <button key={v} role="radio" aria-checked={v === value} className={v === value ? "on" : ""} onClick={() => onChange(v)}>
          {l}
        </button>
      ))}
    </div>
  );
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button role="switch" aria-checked={checked} aria-label={label} className={`switch ${checked ? "on" : ""}`} onClick={() => onChange(!checked)}>
      <span />
    </button>
  );
}

export function Check({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  label: string;
  hint?: string;
}) {
  return (
    <label className="check">
      <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} />
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
    </label>
  );
}

/** Wiersz zadania narzędzia (PDF, OCR) z postępem i przyciskiem „Pokaż”. */
export function JobRow({ label, job, onCancel }: { label: string; job: JobUpdate | undefined; onCancel?: () => void }) {
  const t = useT();
  const status = job?.status ?? "queued";
  const active = status === "queued" || status === "running";
  return (
    <li className={`job status-${status}`}>
      <div className="grow">
        <div className="name">{label}</div>
        {job?.output && status === "done" && <div className="meta">{baseName(job.output)}</div>}
        {active && <Progress value={job?.progress ?? null} running={status === "running"} />}
        {status === "error" && <pre className="error">{job?.error}</pre>}
      </div>
      <span className="meta status-text">
        {status === "done" ? `${t.common.done} ✓` : status === "error" ? t.common.error : status === "cancelled" ? t.common.cancelled : t.common.working}
      </span>
      {active && onCancel && (
        <button className="btn small" onClick={onCancel}>
          {t.common.cancel}
        </button>
      )}
      {status === "done" && job?.output && (
        <button className="btn small" onClick={() => revealItemInDir(job.output!)}>
          {t.common.show}
        </button>
      )}
    </li>
  );
}
