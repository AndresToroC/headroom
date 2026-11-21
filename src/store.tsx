// Shared app state, available to every screen
import { createContext, useContext } from 'react';
import type { ExplainItem, LogDraft } from './dialogs';
import type {
  Drive, HelperStatus, Junk, Lang, LogEntry, Page, ProcGroup, ProcSnapshot, ProgramInfo, RecipeInfo, ScanProgress, ScanSummary,
  ServiceInfo, Settings, StartupEntry, SystemInfo, Toast,
} from './types';

export interface ScanState {
  state: 'idle' | 'running' | 'done';
  root: string;
  admin: boolean;
  progress: ScanProgress | null;
  summary: ScanSummary | null;
  error?: string;
}

/** List loaded on demand */
export interface Loadable<T> { data: T[] | null; busy: boolean; error?: string }

export type ListName = 'startup' | 'services' | 'programs';

export interface Store {
  sys: SystemInfo;
  me: string;
  live: boolean;
  snap: ProcSnapshot | null;
  ramHist: number[];
  hidden: boolean;
  /** User of each PID in other sessions (helper service) */
  users: Record<string, string>;
  drives: Drive[];
  drive: Drive | null;
  setDriveMount: (m: string) => void;
  refreshDrives: () => void;
  scan: ScanState;
  scanVersion: number;
  startScan: () => void;
  cancelScan: () => void;
  junk: Loadable<Junk>;
  measureJunk: () => void;
  recipes: RecipeInfo[];
  startup: Loadable<StartupEntry>;
  services: Loadable<ServiceInfo>;
  programs: Loadable<ProgramInfo>;
  ensure: (what: ListName) => void;
  reload: (what: ListName) => void;
  log: LogEntry[];
  addLog: (e: LogDraft) => void;
  helper: (HelperStatus & { busy?: boolean }) | null;
  installHelper: () => void;
  aiOn: boolean;
  setAiOn: (v: boolean) => void;
  allSessions: boolean;
  setAllSessions: (v: boolean) => void;
  go: (p: Page) => void;
  previewRecipe: (j: Junk) => void;
  previewCustom: (r: RecipeInfo) => void;
  previewClose: (g: ProcGroup) => void;
  previewStartup: (e: StartupEntry, group?: StartupEntry[]) => void;
  previewService: (s: ServiceInfo) => void;
  previewUninstall: (p: ProgramInfo) => void;
  previewUndo: (e: LogEntry) => void;
  explain: (item: ExplainItem) => void;
  lockedInfo: (name: string, why: string) => void;
  toast: (msg: string, opts?: Partial<Toast>) => void;
  settings: Settings;
  updateSettings: (s: Partial<Settings>) => void;
  detected: Lang;
}

export const StoreCtx = createContext<Store>(null as unknown as Store);
export const useStore = () => useContext(StoreCtx);
