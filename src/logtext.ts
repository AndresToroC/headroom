// Text for each activity log entry, resolved in the current language
import { fill, type Fmt } from './i18n';
import type { Dict } from './locales/es';
import type { LogEntry } from './types';

export const LOG_ICON: Record<LogEntry['kind'], string> = {
  start: 'play', scan: 'disk', scanCancel: 'disk', measure: 'trash', recipe: 'trash', close: 'close', kill: 'close',
  startup: 'power', service: 'gear', uninstall: 'apps', leftovers: 'folder', undo: 'undo', helper: 'shield',
};

/** Translated name of a known recipe; otherwise the saved name */
const recName = (d: Dict, n: string) => (d.rec as Record<string, { name: string } | undefined>)[n]?.name ?? n;

export function logTitle(e: LogEntry, d: Dict): string {
  const name = e.name ?? '';
  switch (e.kind) {
    case 'start': return d.lg.tStart;
    case 'scan': return fill(d.lg.tScan, { root: e.root ?? '' }) + (e.admin ? ' · MFT' : '');
    case 'scanCancel': return fill(d.lg.tScanCancel, { root: e.root ?? '' });
    case 'measure': return d.lg.tMeasure;
    case 'recipe': return fill(d.lg.tRecipe, { name: recName(d, name) });
    case 'close': return fill(d.lg.tClose, { name });
    case 'kill': return fill(d.lg.tKill, { name });
    case 'startup': return fill(e.on ? d.lg.tStartupOn : d.lg.tStartupOff, { name });
    case 'service': return fill(e.on ? d.lg.tSvcAuto : d.lg.tSvcManual, { name });
    case 'uninstall': return fill(d.lg.tUninstall, { name });
    case 'leftovers': return fill(d.lg.tLeftovers, { name });
    case 'undo': return fill(d.lg.tUndo, { name });
    case 'helper': return d.lg.tHelper;
  }
}

export function logDetail(e: LogEntry, d: Dict, f: Fmt, ctx: { version: string; lang: string; user: string }): string {
  if (e.ok === false && e.error) return e.error;
  switch (e.kind) {
    case 'start': return fill(d.lg.dStart, { v: ctx.version, lang: ctx.lang.toUpperCase(), user: ctx.user });
    case 'scan': return fill(d.lg.dScan, { files: f.num(e.files ?? 0), size: f.size(e.size ?? 0), secs: Math.round((e.ms ?? 0) / 1000), denied: e.denied ?? 0 });
    case 'measure': return fill(d.lg.dMeasure, { n: e.count ?? 0, size: f.size(e.size ?? 0) });
    case 'recipe': return fill(d.lg.dRecipe, { size: f.size(e.size ?? 0) }) + (e.admin ? ' · ' + d.lg.adminNote : '');
    case 'close':
    case 'kill': return fill(d.lg.dProcs, { n: e.count ?? 0 });
    case 'startup': return fill(d.lg.dEntries, { n: e.count ?? 1 });
    case 'uninstall': return e.ok ? d.lg.dUninstallOk : d.lg.dUninstallLeft;
    case 'leftovers': return fill(d.lg.dLeftovers, { n: e.count ?? 0, size: f.size(e.size ?? 0) });
    default: return '';
  }
}
