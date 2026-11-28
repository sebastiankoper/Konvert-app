import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { EngineStatus, FileInfo, JobRequest, JobUpdate } from "./types";

export const api = {
  listEngines: () => invoke<EngineStatus[]>("list_engines"),
  redetectEngines: () => invoke<EngineStatus[]>("redetect_engines"),
  inspectFiles: (paths: string[]) => invoke<FileInfo[]>("inspect_files", { paths }),
  startJobs: (jobs: JobRequest[]) => invoke<void>("start_jobs", { jobs }),
  initialFiles: () => invoke<string[]>("initial_files"),
  cancelJob: (id: string) => invoke<boolean>("cancel_job", { id }),
  onJobUpdate: (cb: (u: JobUpdate) => void): Promise<UnlistenFn> =>
    listen<JobUpdate>("job-update", (e) => cb(e.payload)),
};
