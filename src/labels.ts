import type { Category, QueueItem, TargetOption } from "./types";

export const CATEGORY_LABEL: Record<Category, string> = {
  image: "Obrazy",
  audio: "Audio",
  video: "Wideo",
  document: "Dokumenty",
  spreadsheet: "Arkusze",
  presentation: "Prezentacje",
  pdf: "PDF",
  ebook: "E-booki",
  markup: "Tekst i znaczniki",
  data: "Dane",
};

export const CATEGORY_ICON: Record<Category, string> = {
  image: "🖼️",
  audio: "🎵",
  video: "🎬",
  document: "📄",
  spreadsheet: "📊",
  presentation: "📽️",
  pdf: "📕",
  ebook: "📚",
  markup: "📝",
  data: "🧩",
};

/** Preferowane formaty docelowe dla kategorii pliku źródłowego. */
const PREFERRED: Record<Category, string[]> = {
  image: ["png", "jpg", "webp"],
  audio: ["mp3", "wav", "flac"],
  video: ["mp4", "webm", "mp3"],
  document: ["pdf", "docx"],
  spreadsheet: ["pdf", "xlsx", "csv"],
  presentation: ["pdf", "pptx"],
  pdf: ["png", "txt"],
  ebook: ["epub", "pdf", "mobi"],
  markup: ["docx", "html", "pdf"],
  data: ["yaml", "json"],
};

export function defaultTarget(category: Category | null, ext: string, targets: TargetOption[]): string | null {
  const available = targets.filter((t) => t.available && t.format !== ext);
  const prefs = category ? PREFERRED[category] : [];
  for (const p of prefs) {
    if (available.some((t) => t.format === p)) return p;
  }
  return available[0]?.format ?? null;
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`;
}

export function statusLabel(item: QueueItem): string {
  switch (item.status) {
    case "idle":
      return "Gotowy";
    case "queued":
      return "W kolejce";
    case "running":
      return item.progress != null && item.progress > 0
        ? `Konwersja ${Math.round(item.progress * 100)}%`
        : "Konwersja…";
    case "done":
      return "Gotowe";
    case "error":
      return "Błąd";
    case "cancelled":
      return "Anulowano";
  }
}
