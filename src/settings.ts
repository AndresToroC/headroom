// Per-user settings and system info.
// Inside the app it is saved by Rust to %APPDATA%\Headroom\config.json; in the dev browser, to localStorage.
import { invoke } from '@tauri-apps/api/core';
import type { Settings, SystemInfo, ThemeSetting } from './types';

const DEFAULTS: Settings = { language: 'auto', theme: 'system', closeToTray: true };
const KEY = 'headroom-settings';

export const inTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function loadSettings(): Promise<Settings> {
  if (inTauri()) {
    try { return { ...DEFAULTS, ...(await invoke<Settings>('get_settings')) }; } catch { /* use the fallback */ }
  }
  try { return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) || '{}') }; } catch { return DEFAULTS; }
}

export async function saveSettings(s: Settings): Promise<void> {
  if (inTauri()) {
    try { await invoke('save_settings', { settings: s }); return; } catch { /* use the fallback */ }
  }
  try { localStorage.setItem(KEY, JSON.stringify(s)); } catch { /* no storage */ }
}

export async function loadSystemInfo(): Promise<SystemInfo> {
  const nav = typeof navigator !== 'undefined' ? [...navigator.languages] : [];
  if (inTauri()) {
    try {
      const info = await invoke<SystemInfo>('system_info');
      return { ...info, locales: [...info.locales, ...nav] };
    } catch { /* use the fallback */ }
  }
  return { locales: nav, user: 'alex', version: '1.0.0', session: 2 };
}

/** Syncs the native Windows title bar with the chosen theme */
export async function applyWindowTheme(t: ThemeSetting): Promise<void> {
  if (!inTauri()) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().setTheme(t === 'system' ? null : t);
  } catch { /* unsupported version */ }
}
