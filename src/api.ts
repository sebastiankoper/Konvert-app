import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  EngineStatus,
  FileInfo,
  JobRequest,
  JobUpdate,
  OcrPreviewPage,
  Options,
  Preset,
  Quality,
  Settings,
  ToolJob,
} from "./types";

export const api = {
  listEngines: () => invoke<EngineStatus[]>("list_engines"),
  redetectEngines: () => invoke<EngineStatus[]>("redetect_engines"),
  inspectFiles: (paths: string[]) => invoke<FileInfo[]>("inspect_files", { paths }),
  startJobs: (jobs: JobRequest[]) => invoke<void>("start_jobs", { jobs }),
  startTools: (jobs: ToolJob[]) => invoke<void>("start_tools", { jobs }),
  takePendingFiles: () => invoke<string[]>("take_pending_files"),
  cancelJob: (id: string) => invoke<boolean>("cancel_job", { id }),
  getSettings: () => invoke<Settings>("get_settings"),
  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),
  getPresets: () => invoke<Preset[]>("get_presets"),
  defaultPresets: () => invoke<Preset[]>("default_presets"),
  savePresets: (presets: Preset[]) => invoke<void>("save_presets", { presets }),
  pdfThumbnails: (path: string) => invoke<string[]>("pdf_thumbnails", { path }),
  imageThumbnails: (paths: string[], size?: number) =>
    invoke<(string | null)[]>("image_thumbnails", { paths, size: size ?? null }),
  estimateImages: (paths: string[], to: string, quality: Quality, options: Options) =>
    invoke<number>("estimate_images", { paths, to, quality, options }),
  ocrPreview: (path: string, lang: string, deskew: boolean) =>
    invoke<OcrPreviewPage[]>("ocr_preview", { path, lang, deskew }),
  onJobUpdate: (cb: (u: JobUpdate) => void): Promise<UnlistenFn> =>
    listen<JobUpdate>("job-update", (e) => cb(e.payload)),
  onFilesAdded: (cb: () => void): Promise<UnlistenFn> => listen("files-added", () => cb()),
  onOcrProgress: (cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> =>
    listen<{ done: number; total: number }>("ocr-progress", (e) => cb(e.payload)),
};

let counter = 0;
export const newId = (tag: string) => `${tag}-${Date.now().toString(36)}-${(counter++).toString(36)}`;
