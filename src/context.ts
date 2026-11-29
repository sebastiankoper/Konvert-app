import { createContext, useContext } from "react";
import type { EngineStatus, JobUpdate, Preset, Settings } from "./types";

export type View = "convert" | "pdf" | "ocr" | "photos" | "presets" | "settings";

export interface AppState {
  settings: Settings;
  updateSettings: (patch: Partial<Settings>) => void;
  engines: EngineStatus[];
  setEngines: (e: EngineStatus[]) => void;
  presets: Preset[];
  savePresets: (p: Preset[]) => Promise<void>;
  /** Ostatni stan każdego zadania (po id). */
  jobs: Record<string, JobUpdate>;
  /** Zaznacza zadania jako zlecone, zanim backend przyśle pierwszą aktualizację. */
  markQueued: (ids: string[]) => void;
  go: (v: View) => void;
  /** Zestaw wybrany w widoku „Zestawy” do użycia w kolejce. */
  usePreset: (p: Preset) => void;
  /** Pliki przekazane do kolejki konwersji z innego widoku. */
  sendToConvert: (paths: string[]) => void;
}

export const AppContext = createContext<AppState>(null as unknown as AppState);
export const useApp = () => useContext(AppContext);

/** Czy silnik o danym id jest dostępny. */
export const hasEngine = (engines: EngineStatus[], id: string) => engines.some((e) => e.id === id && e.available);
