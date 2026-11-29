import type { Category, Options, QueueItem, TargetOption } from "./types";
import type { Strings } from "./i18n";

/** Kolejność kategorii na listach. */
export const CATEGORIES: Category[] = [
  "image",
  "video",
  "audio",
  "document",
  "pdf",
  "spreadsheet",
  "presentation",
  "ebook",
  "markup",
  "data",
  "archive",
  "font",
  "subtitle",
];

/** Preferowane formaty docelowe dla kategorii pliku źródłowego. */
const PREFERRED: Record<Category, string[]> = {
  image: ["jpg", "png", "webp"],
  audio: ["mp3", "wav", "flac"],
  video: ["mp4", "webm", "mp3"],
  document: ["pdf", "docx"],
  spreadsheet: ["pdf", "xlsx", "csv"],
  presentation: ["pdf", "pptx"],
  pdf: ["docx", "png", "txt"],
  ebook: ["epub", "pdf", "azw3"],
  markup: ["docx", "html", "pdf"],
  data: ["yaml", "json"],
  archive: ["zip", "7z"],
  font: ["woff2", "ttf", "otf"],
  subtitle: ["srt", "vtt"],
};

/** Formaty do wyboru w edytorze zestawu (bez plików nie wiemy, co obsłuży silnik). */
export const PRESET_TARGETS: Record<Category, string[]> = {
  image: ["jpg", "png", "webp", "avif", "heic", "gif", "tiff", "bmp", "ico", "pdf"],
  audio: ["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus"],
  video: ["mp4", "webm", "mkv", "mov", "avi", "gif", "mp3", "m4a", "jpg", "png"],
  document: ["pdf", "docx", "odt", "rtf", "txt", "html", "md"],
  spreadsheet: ["pdf", "xlsx", "ods", "csv"],
  presentation: ["pdf", "pptx", "odp"],
  pdf: ["pdf", "docx", "txt", "jpg", "png"],
  ebook: ["epub", "azw3", "mobi", "pdf", "docx", "txt"],
  markup: ["docx", "html", "pdf", "md", "txt"],
  data: ["json", "yaml", "toml", "csv", "xml"],
  archive: ["zip", "7z", "tar"],
  font: ["woff2", "woff", "ttf", "otf"],
  subtitle: ["srt", "vtt", "ass"],
};

export function defaultTarget(category: Category | null, ext: string, targets: TargetOption[]): string | null {
  const available = targets.filter((t) => t.available && t.format !== ext);
  const prefs = category ? PREFERRED[category] : [];
  for (const p of prefs) {
    if (available.some((t) => t.format === p)) return p;
  }
  return available[0]?.format ?? null;
}

export function formatSize(bytes: number, lang: "pl" | "en" = "pl"): string {
  const fmt = (v: number) =>
    v.toLocaleString(lang === "pl" ? "pl-PL" : "en-GB", { maximumFractionDigits: v < 10 ? 1 : 0 });
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${fmt(v)} ${units[i]}`;
}

/** Etykieta formatu docelowego, np. „Klatki JPG” przy wideo albo „MP4 (ten sam format)”. */
export function targetLabel(t: Strings, from: Category | null, ext: string, to: string): string {
  const up = to.toUpperCase();
  if (from === "video" && (to === "jpg" || to === "png")) return t.convert.framesLabel(up);
  if (to === ext) return t.convert.sameFormat(up);
  return up;
}

export function statusLabel(t: Strings, item: Pick<QueueItem, "status" | "progress">): string {
  switch (item.status) {
    case "idle":
      return t.common.waiting;
    case "queued":
      return t.common.queued;
    case "running":
      return item.progress != null && item.progress > 0
        ? t.common.progress(Math.round(item.progress * 100))
        : t.common.running;
    case "done":
      return t.common.done;
    case "error":
      return t.common.error;
    case "cancelled":
      return t.common.cancelled;
  }
}

export function shortPath(p: string) {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts.length > 2 ? `…/${parts.slice(-2).join("/")}` : p;
}

export function dirOf(p: string) {
  const i = Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
  return i > 0 ? p.slice(0, i) : p;
}

export function joinPath(dir: string, name: string) {
  const sep = dir.includes("\\") ? "\\" : "/";
  return dir.endsWith(sep) ? dir + name : dir + sep + name;
}

export function baseName(p: string) {
  return p.split(/[\\/]/).pop() ?? p;
}

export function extOf(p: string) {
  const n = baseName(p);
  const i = n.lastIndexOf(".");
  return i > 0 ? n.slice(i + 1).toLowerCase() : "";
}

/** „1:02:30” / „0:15” / „90” → sekundy. */
export function parseTime(s: string): number | null {
  const v = s.trim().replace(",", ".");
  if (!v) return null;
  const parts = v.split(":");
  if (parts.length > 3 || parts.some((p) => p === "" || isNaN(Number(p)))) return null;
  return parts.reduce((acc, p) => acc * 60 + Number(p), 0);
}

export function formatTime(sec: number | null | undefined): string {
  if (sec == null) return "";
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = Math.round((sec % 60) * 10) / 10;
  const ss = s < 10 ? `0${s}` : `${s}`;
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** Czy ustawienia różnią się od domyślnych. */
export function hasOptions(o: Options): boolean {
  return Object.values(o).some((v) => v !== null && v !== undefined && v !== false && v !== "");
}

/** Usuwa puste pola, żeby zestawy zapisywały się czytelnie. */
export function cleanOptions(o: Options): Options {
  const r: Options = {};
  for (const [k, v] of Object.entries(o)) {
    if (v !== null && v !== undefined && v !== false && v !== "") (r as Record<string, unknown>)[k] = v;
  }
  return r;
}
