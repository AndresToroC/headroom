// Access to the Rust core. Outside the app (dev browser) sample data is used.
import { invoke } from '@tauri-apps/api/core';
import { inTauri } from './settings';
import * as mock from './mock';
import type {
  ActionResult, ConsoleLine, Drive, HelperStatus, Junk, Leftover, LineKind, LogEntry, NodeView, ProcSnapshot, ProgramInfo,
  RecipeInfo, ScanProgress, ScanSummary, ServiceInfo, StartupEntry, UpdateInfo,
} from './types';

export const live = inTauri;

export async function processes(): Promise<ProcSnapshot> {
  return live() ? invoke<ProcSnapshot>('processes') : mock.processes();
}
/** User of each process across all sessions (requires the helper service) */
export async function processUsers(): Promise<Record<string, string>> {
  return live() ? invoke<Record<string, string>>('process_users') : {};
}
export async function drives(): Promise<Drive[]> {
  return live() ? invoke<Drive[]>('drives') : mock.drives();
}
export async function junk(): Promise<Junk[]> {
  return live() ? invoke<Junk[]>('junk') : mock.junk();
}
export async function recipesList(): Promise<RecipeInfo[]> {
  return live() ? invoke<RecipeInfo[]>('recipes_list') : mock.recipes();
}
export async function startupEntries(): Promise<StartupEntry[]> {
  return live() ? invoke<StartupEntry[]>('startup_entries') : mock.startup();
}
export async function servicesList(): Promise<ServiceInfo[]> {
  return live() ? invoke<ServiceInfo[]>('services_list') : mock.services();
}
export async function programsList(): Promise<ProgramInfo[]> {
  return live() ? invoke<ProgramInfo[]>('programs_list') : mock.programs();
}
export async function leftoversFind(program: ProgramInfo): Promise<Leftover[]> {
  return live() ? invoke<Leftover[]>('leftovers_find', { program }) : mock.leftovers(program);
}
export async function scanView(path: number[]): Promise<NodeView | null> {
  return live() ? invoke<NodeView | null>('scan_view', { path }) : mock.scanView(path);
}
export async function scanSummary(): Promise<ScanSummary | null> {
  return live() ? invoke<ScanSummary | null>('scan_summary') : null;
}
export async function scanCancel(): Promise<void> {
  if (live()) await invoke('scan_cancel'); else mock.scanCancel();
}

/** Starts the scan; progress and completion arrive as events. `admin` uses the helper service (reads the MFT). */
export async function scanStart(root: string, admin: boolean, onProgress: (p: ScanProgress) => void, onDone: (s: ScanSummary, admin: boolean) => void): Promise<() => void> {
  if (!live()) return mock.scanStart(root, onProgress, s => onDone(s, admin));
  const { listen } = await import('@tauri-apps/api/event');
  const un1 = await listen<ScanProgress>('scan-progress', e => onProgress(e.payload));
  const un2 = await listen<{ summary: ScanSummary; admin: boolean }>('scan-done', e => { onDone(e.payload.summary, e.payload.admin); un1(); un2(); });
  try {
    await invoke('scan_start', { root, admin });
  } catch (e) {
    un1(); un2();
    throw e;
  }
  return () => { un1(); un2(); };
}

/* ---------- Actions with live output ---------- */
let actionN = 0;

/**
 * Runs an action in the core. Each output line arrives through `onLine`; the promise resolves when it finishes.
 * Kinds: close, kill, startup, service, recipe, uninstall, leftovers, undo.
 */
export async function runAction(kind: string, args: unknown, onLine: (l: ConsoleLine) => void): Promise<ActionResult> {
  if (!live()) return mock.runAction(kind, args, onLine);
  const id = Date.now() * 100 + (++actionN % 100);
  const { listen } = await import('@tauri-apps/api/event');
  return new Promise<ActionResult>((resolve, reject) => {
    let unLine: (() => void) | null = null;
    let unDone: (() => void) | null = null;
    const stop = () => { unLine?.(); unDone?.(); };
    Promise.all([
      listen<{ id: number; text: string; k: LineKind }>('action-line', e => { if (e.payload.id === id) onLine({ text: e.payload.text, k: e.payload.k }); }),
      listen<{ id: number } & ActionResult>('action-done', e => {
        if (e.payload.id !== id) return;
        stop();
        resolve({ ok: e.payload.ok, data: e.payload.data, error: e.payload.error });
      }),
    ]).then(([a, b]) => {
      unLine = a; unDone = b;
      return invoke('action_run', { id, kind, args });
    }).catch(e => { stop(); reject(e); });
  });
}

/* ---------- Persistent activity log ---------- */
export async function logList(): Promise<LogEntry[]> {
  return live() ? invoke<LogEntry[]>('log_list') : [];
}
export async function logAdd(entry: LogEntry): Promise<void> {
  if (live()) await invoke('log_add', { entry });
}
export async function logPatch(id: number, fields: Partial<LogEntry>): Promise<void> {
  if (live()) await invoke('log_patch', { id, fields });
}

/* ---------- Helper service, Windows startup and updates ---------- */
export async function helperStatus(): Promise<HelperStatus> {
  if (!live()) return { installed: false, running: false, version: '', perMachine: false };
  const r = await invoke<{ status: { installed: boolean; running: boolean; version: string }; perMachine: boolean }>('helper_status');
  return { ...r.status, perMachine: r.perMachine };
}
export async function helperInstall(): Promise<void> {
  if (live()) await invoke('helper_install');
}
export async function autostartGet(): Promise<boolean> {
  return live() ? invoke<boolean>('autostart_get') : false;
}
export async function autostartSet(on: boolean): Promise<void> {
  if (live()) await invoke('autostart_set', { on });
}
export async function updateCheck(): Promise<UpdateInfo> {
  return live() ? invoke<UpdateInfo>('update_check') : { configured: false, current: '1.0.0', available: false };
}
export async function openUrl(url: string): Promise<void> {
  if (live()) await invoke('open_url', { url }); else window.open(url, '_blank', 'noopener');
}

/* ---------- AI explanation (optional, with the user's own key) ---------- */
export interface AiItem { kind: string; name: string; exe?: string; path?: string; company?: string; extra?: string }
export async function aiStatus(): Promise<boolean> {
  return live() ? invoke<boolean>('ai_status') : false;
}
export async function aiSetKey(key: string): Promise<void> {
  if (live()) await invoke('ai_set_key', { key });
}
export async function aiExplain(item: AiItem, lang: string): Promise<string> {
  if (!live()) throw 'no-key';
  return invoke<string>('ai_explain', { item, lang });
}
