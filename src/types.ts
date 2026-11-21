// Shared types for the Headroom UI (data comes from the Rust core, in bytes)

export type Lang = 'es' | 'en' | 'ru';
export type LangSetting = 'auto' | Lang;
export type ThemeSetting = 'system' | 'light' | 'dark';

export interface Settings {
  language: LangSetting;
  theme: ThemeSetting;
  /** When the window is closed, Headroom stays in the tray */
  closeToTray: boolean;
}

export interface SystemInfo {
  locales: string[];
  user: string;
  version: string;
  session: number;
}

export type Plural = { one: string; other: string; few?: string; many?: string };
export type Risk = 'bajo' | 'medio' | 'revisar' | 'alto';
export type Page = 'resumen' | 'disco' | 'memoria' | 'inicio' | 'programas' | 'registro' | 'config';
export type Cat = 'virt' | 'games' | 'sys' | 'junk' | 'apps' | 'user' | 'folder' | 'files' | 'free' | 'denied';

/* ---------- Memory ---------- */
export interface ProcKid { pid: number; ws: number; private: number; services: string[] }
export interface ProcGroup {
  id: string; exe: string; name: string; company: string; path: string;
  session: number; user: string; procs: number; ws: number; private: number; kids: ProcKid[];
}
export interface ProcSnapshot { total: number; available: number; session: number; processes: number; groups: ProcGroup[] }

/* ---------- Disk ---------- */
export interface Drive { mount: string; label: string; fs: string; total: number; free: number; removable: boolean }
export interface ScanProgress { root: string; files: number; bytes: number; dirs: number; denied: number; elapsedMs: number; admin?: boolean; note?: string }
export interface ScanSummary { root: string; size: number; files: number; dirs: number; denied: number; elapsedMs: number; finishedAt: number; cancelled: boolean }
export interface ChildView { index: number; name: string; size: number; files: number; kind: 0 | 1 | 2; denied: boolean; expandable: boolean }
export interface NodeView { path: string; name: string; size: number; files: number; crumbs: string[]; children: ChildView[] }
export interface JunkDetail { label: string; size: number; count: number }
export interface Junk {
  id: string; found: boolean; size: number; reclaim: number; count: number;
  denied: boolean; needsScan: boolean; paths: string[]; details: JunkDetail[];
}

/* ---------- Recipes ---------- */
export interface RecipeStep { op: string; admin: boolean; optional: boolean; line?: string | null; path?: string | null; days?: number | null; paths: string[]; suffix?: string | null }
export interface RecipeInfo { id: string; name?: string | null; icon: string; risk: Risk; close: string[]; steps: RecipeStep[]; custom: boolean }

/* ---------- Startup, services and programs ---------- */
export interface StartupEntry {
  id: string; name: string; command: string; path: string; publisher: string;
  source: 'run' | 'folder' | 'task' | 'store'; scope: 'user' | 'machine'; location: string; enabled: boolean;
  /** Registry value, file, task path or Store family\task */
  target: string;
  hive: 'HKCU' | 'HKLM';
  /** StartupApproved subkey: Run, Run32 or StartupFolder */
  approved: string;
}
export interface ServiceInfo {
  name: string; display: string; pid: number; running: boolean;
  start: 'auto' | 'delayed' | 'manual' | 'disabled' | 'other'; path: string; company: string; description: string;
}
export interface ProgramInfo {
  id: string; name: string; publisher: string; version: string; size: number | null; date: string | null;
  source: 'win32' | 'win32user' | 'msi' | 'store'; method: string; location: string;
}

/* ---------- Uninstall: leftovers ---------- */
export type LeftoverKind = 'file' | 'reg' | 'svc' | 'drv' | 'task' | 'run' | 'lnk' | 'fw' | 'wsl';
export type LeftoverConf = 'seguro' | 'revisar' | 'compartido';
export type LeftoverWhy = 'install' | 'name' | 'vendor' | 'big' | 'vhdx' | 'wsl' | 'startup' | 'shortcut';
export interface Leftover {
  id: string; kind: LeftoverKind; target: string; extra: string; size: number | null;
  conf: LeftoverConf; scope: 'user' | 'machine'; why: LeftoverWhy;
}

/* ---------- Helper service, updates ---------- */
export interface HelperStatus { installed: boolean; running: boolean; version: string; perMachine: boolean }
export interface UpdateInfo { configured: boolean; current: string; latest?: string | null; url?: string | null; notes?: string | null; available: boolean; error?: string | null }

/* ---------- Actions ---------- */
export type LineKind = 'cmd' | 'out' | 'err' | 'warn' | 'dim' | 'ok';
export interface ConsoleLine { text: string; k: LineKind }
export interface ActionResult { ok: boolean; data: any; error?: string | null } // eslint-disable-line @typescript-eslint/no-explicit-any

/** Data needed to undo an action from the activity log */
export type UndoData =
  | { type: 'startup'; items: { entry: StartupEntry; prev: boolean }[] }
  | { type: 'service'; name: string; prev: string }
  | { type: 'leftovers'; batch: string; machine: boolean };

/* ---------- Activity log ---------- */
export type LogKind =
  | 'start' | 'scan' | 'scanCancel' | 'measure'
  | 'recipe' | 'close' | 'kill' | 'startup' | 'service' | 'uninstall' | 'leftovers' | 'undo' | 'helper';
export interface LogEntry {
  id: number;
  at: number;
  kind: LogKind;
  ok?: boolean;
  /** Main text, already resolved (app, recipe, program name…) */
  name?: string;
  root?: string;
  files?: number;
  size?: number;
  ms?: number;
  denied?: number;
  count?: number;
  admin?: boolean;
  /** For startup and services: the new state (true = enabled / automatic) */
  on?: boolean;
  error?: string;
  /** Last console lines */
  lines?: ConsoleLine[];
  undo?: UndoData;
  undone?: boolean;
}

export interface Toast {
  id: number;
  msg: string;
  icon?: string;
  tone?: string;
}
