export type Category =
  | "image"
  | "audio"
  | "video"
  | "document"
  | "spreadsheet"
  | "presentation"
  | "pdf"
  | "ebook"
  | "markup"
  | "data"
  | "archive"
  | "font"
  | "subtitle";

export type Quality = "low" | "medium" | "high";

export interface TargetOption {
  format: string;
  label: string;
  category: Category;
  engineId: string;
  engineName: string;
  available: boolean;
}

export interface FileInfo {
  path: string;
  name: string;
  ext: string;
  size: number;
  category: Category | null;
  targets: TargetOption[];
}

export interface EngineStatus {
  id: string;
  name: string;
  available: boolean;
  path: string | null;
  homepage: string;
  conversionCount: number;
  bundled: boolean;
}

export type JobStatus = "queued" | "running" | "done" | "error" | "cancelled";

export interface JobUpdate {
  id: string;
  status: JobStatus;
  progress: number | null;
  output: string | null;
  error: string | null;
  engine: string | null;
}

/** Szczegółowe ustawienia konwersji (wszystkie opcjonalne). */
export interface Options {
  height?: number | null;
  trimStart?: number | null;
  trimEnd?: number | null;
  maxMb?: number | null;
  audioKbps?: number | null;
  frameEvery?: number | null;
  maxSide?: number | null;
  scalePercent?: number | null;
  maxKb?: number | null;
  imageQuality?: number | null;
  stripMetadata?: boolean;
  watermark?: string | null;
  grayscale?: boolean;
  pages?: string | null;
  dpi?: number | null;
  pdfa?: boolean;
}

export interface JobRequest {
  id: string;
  input: string;
  to: string;
  quality: Quality;
  outputDir: string | null;
  options: Options;
}

export interface PdfPage {
  path: string;
  page: number;
  rotate: number;
}

export type OcrFormat = "docx" | "pdf" | "txt";

export type Tool =
  | { kind: "pdfCompose"; pages: PdfPage[]; compress: Quality | null; password: string | null }
  | { kind: "pdfSplit"; input: string; ranges: string | null }
  | { kind: "pdfCompress"; input: string; level: Quality }
  | { kind: "pdfProtect"; input: string; password: string }
  | { kind: "pdfUnlock"; input: string; password: string }
  | { kind: "pdfA"; input: string }
  | { kind: "ocr"; input: string; lang: string; format: OcrFormat; deskew: boolean; text: string | null };

export interface ToolJob {
  id: string;
  tool: Tool;
  outputDir: string | null;
}

export interface Settings {
  theme: "light" | "dark" | "system";
  language: "pl" | "en";
  explorerMenu: boolean;
  outputDir: string | null;
  checkUpdates: boolean;
}

export interface Preset {
  id: string;
  name: string;
  nameEn?: string | null;
  icon: string;
  builtin: boolean;
  categories: Category[];
  to: string;
  quality: Quality;
  options: Options;
  merge: boolean;
  compress: Quality | null;
}

export interface OcrWord {
  text: string;
  conf: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface OcrPreviewPage {
  image: string;
  width: number;
  height: number;
  words: OcrWord[];
  text: string;
}

export interface QueueItem extends FileInfo {
  key: string;
  target: string | null;
  options: Options;
  /** Nazwa zestawu, z którego pochodzą ustawienia. */
  preset: string | null;
  status: JobStatus | "idle";
  progress: number | null;
  jobId: string | null;
  output: string | null;
  error: string | null;
  engine: string | null;
}
