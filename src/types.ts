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
  | "data";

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

export interface JobRequest {
  id: string;
  input: string;
  to: string;
  quality: Quality;
  outputDir: string | null;
}

export interface QueueItem extends FileInfo {
  key: string;
  target: string | null;
  status: JobStatus | "idle";
  progress: number | null;
  jobId: string | null;
  output: string | null;
  error: string | null;
  engine: string | null;
}
