// Sample data for testing the UI in the browser (outside the app there is no system access)
import type { ActionResult, ChildView, ConsoleLine, Drive, Junk, Leftover, NodeView, ProcGroup, ProcSnapshot, ProgramInfo, RecipeInfo, ScanProgress, ScanSummary, ServiceInfo, StartupEntry } from './types';

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const g = (n: number) => Math.round(n * GB);

function grp(exe: string, name: string, company: string, session: number, user: string, procs: number, ws: number, priv: number, services: string[][] = []): ProcGroup {
  const kids = Array.from({ length: procs }, (_, i) => ({
    pid: 1000 + Math.floor(Math.random() * 30000),
    ws: Math.round((ws * GB) / procs * (i === 0 ? 1.6 : 0.9)),
    private: Math.round((priv * GB) / procs),
    services: services[i] ?? [],
  }));
  return { id: exe.toLowerCase() + '|' + session, exe, name, company, path: '', session, user, procs, ws: g(ws), private: g(priv), kids };
}

let tick = 0;
export async function processes(): Promise<ProcSnapshot> {
  tick++;
  const j = (v: number) => v * (1 + 0.03 * Math.sin(tick));
  return {
    total: g(31.8), available: g(j(9.1)), session: 2, processes: 367,
    groups: [
      grp('vmmemWSL', 'vmmemWSL', '', 2, 'alex', 1, 4.1, 4.0),
      grp('brave.exe', 'Brave Browser', 'Brave Software, Inc.', 2, 'alex', 21, j(3.0), 2.5),
      grp('claude.exe', 'Claude', 'Anthropic, PBC', 2, 'alex', 13, 2.6, 2.2),
      grp('Code.exe', 'Visual Studio Code', 'Microsoft Corporation', 2, 'alex', 11, 1.8, 1.5),
      grp('svchost.exe', 'Host Process for Windows Services', 'Microsoft Corporation', 0, '', 90, 1.8, 1.3, [['SysMain'], ['Windows Update'], ['Task Scheduler', 'User Profile Service'], ['DNS Client']]),
      grp('Spotify.exe', 'Spotify', 'Spotify Ltd', 2, 'alex', 8, 1.2, 0.9),
      grp('Postman.exe', 'Postman', 'Postman, Inc.', 2, 'alex', 5, 1.1, 0.9),
      grp('chrome.exe', 'Google Chrome', 'Google LLC', 2, 'alex', 11, 0.9, 0.7),
      grp('EPSecurityService.exe', 'EPSecurityService', '', 0, '', 1, 0.8, 0.6),
      grp('Docker Desktop.exe', 'Docker Desktop', 'Docker Inc.', 2, 'alex', 4, 0.6, 0.5),
      grp('Memory Compression', 'Memory Compression', '', 0, '', 1, 0.5, 0.01),
      grp('lsass.exe', 'lsass', '', 0, '', 1, 0.03, 0.02),
      grp('ms-teams.exe', 'Microsoft Teams', 'Microsoft Corporation', 1, 'sam', 6, 0.9, 0.7),
    ],
  };
}

export async function drives(): Promise<Drive[]> {
  return [{ mount: 'C:\\', label: 'Windows', fs: 'NTFS', total: g(464.7), free: g(17.9), removable: false }];
}

export async function junk(): Promise<Junk[]> {
  const j = (id: string, size: number, reclaim: number, extra: Partial<Junk> = {}): Junk =>
    ({ id, found: size > 0, size: g(size), reclaim: g(reclaim), count: 0, denied: false, needsScan: false, paths: [], details: [], ...extra });
  await new Promise(r => setTimeout(r, 900));
  return [
    j('temp', 15.6, 14.7, { count: 4812, paths: ['C:\\Users\\alex\\AppData\\Local\\Temp'], details: [{ label: 'old', size: g(14.7), count: 3906 }, { label: 'swap', size: g(14.0), count: 13 }] }),
    j('docker', 84.8, 0, { paths: ['C:\\Users\\alex\\AppData\\Local\\Docker\\wsl\\disk\\docker_data.vhdx'], details: [{ label: 'docker_data.vhdx', size: g(84.8), count: 1 }] }),
    j('wsl', 0, 0),
    j('hiber', 12.7, 12.7, { paths: ['C:\\hiberfil.sys'] }),
    j('pagefile', 24.2, 0, { paths: ['C:\\pagefile.sys'] }),
    j('npm', 8.0, 8.0, { count: 42582, paths: ['C:\\Users\\alex\\AppData\\Local\\npm-cache'] }),
    j('pip', 0, 0),
    j('browsers', 1.7, 1.7, { details: [{ label: 'Brave', size: g(1.5), count: 13971 }, { label: 'Edge', size: g(0.12), count: 2015 }, { label: 'Chrome', size: g(0.07), count: 676 }] }),
    j('wer', 0.15, 0.15),
    j('wu', 0.22, 0.22),
    j('recycle', 0.3, 0.3, { count: 17 }),
    j('windowsold', 0, 0),
    j('nodemods', 0, 0, { needsScan: true }),
  ];
}

export async function startup(): Promise<StartupEntry[]> {
  const e = (name: string, publisher: string, source: StartupEntry['source'], scope: StartupEntry['scope'], enabled = true, path = ''): StartupEntry =>
    ({ id: source + ':' + name, name, command: path, path, publisher, source, scope, location: source === 'run' ? (scope === 'user' ? 'HKCU' : 'HKLM') + '\\Software\\Microsoft\\Windows\\CurrentVersion\\Run' : '', enabled,
      target: name, hive: scope === 'user' ? 'HKCU' : 'HKLM', approved: source === 'folder' ? 'StartupFolder' : source === 'run' ? 'Run' : '' });
  return [
    e('Microsoft OneDrive', 'Microsoft Corporation', 'run', 'user'),
    e('Riot Client', 'Riot Games, Inc.', 'run', 'user'),
    e('Steam', 'Valve Corporation', 'run', 'user'),
    e('Docker Desktop Launcher', 'Docker Inc.', 'run', 'user', false),
    e('RazerAppEngineLauncher.exe', 'Razer Inc.', 'run', 'user'),
    e('Windows Security notification icon', 'Microsoft Corporation', 'run', 'machine', true, 'C:\\Windows\\System32\\SecurityHealthSystray.exe'),
    e('SteelSeries GG', 'SteelSeries A/S', 'run', 'machine'),
    e('Vanguard Tray', 'Riot Games, Inc.', 'run', 'machine'),
    e('AnyDesk', '', 'folder', 'machine'),
    e('Microsoft Teams', '', 'store', 'user'),
    e('Spotify', '', 'store', 'user'),
  ];
}

export async function services(): Promise<ServiceInfo[]> {
  const s = (name: string, display: string, company: string, start: ServiceInfo['start'], running = true): ServiceInfo =>
    ({ name, display, pid: running ? 4000 : 0, running, start, path: '', company, description: '' });
  return [
    s('AnyDesk', 'AnyDesk Service', 'AnyDesk Software GmbH', 'auto'),
    s('EPSecurityService', 'Bitdefender Endpoint Security Service', 'Bitdefender', 'auto'),
    s('ClickToRunSvc', 'Microsoft Office Click-to-Run Service', 'Microsoft Corporation', 'auto'),
    s('CortexLauncherService', 'CortexLauncherService', 'Razer Inc.', 'auto'),
    s('HapticService', 'Haptic Service', 'Wyvrn, a Razer company.', 'auto'),
    s('WireGuardManager', 'WireGuard Manager', 'WireGuard LLC', 'auto'),
    s('vgc', 'vgc', 'Riot Games, Inc.', 'manual'),
    s('com.docker.service', 'Docker Desktop Service', 'Docker Inc.', 'manual', false),
  ];
}

export async function programs(): Promise<ProgramInfo[]> {
  const p = (name: string, publisher: string, size: number | null, date: string | null, source: ProgramInfo['source'], version = '1.0'): ProgramInfo =>
    ({ id: name, name, publisher, version, size: size == null ? null : g(size), date, source, method: source === 'msi' ? 'msiexec /x {GUID}' : '"C:\\Program Files\\' + name + '\\uninstall.exe"', location: 'C:\\Program Files\\' + name });
  return [
    p('VALORANT', 'Riot Games, Inc', 32.7, null, 'win32user'),
    p('Docker Desktop', 'Docker Inc.', 3.3, null, 'win32', '4.36.0'),
    p('Microsoft Edge', 'Microsoft Corporation', 2.35, '2026-11-21', 'win32'),
    p('Bitdefender Endpoint Security Tools', 'Bitdefender', 1.24, '2026-10-05', 'win32'),
    p('Microsoft .NET SDK 8.0.423 (x64)', 'Microsoft Corporation', 0.92, null, 'win32'),
    p('Blender', 'Blender Foundation', 0.89, '2026-11-10', 'msi'),
    p('Razer Cortex', 'Razer Inc.', 0.63, '2026-10-11', 'win32'),
    p('Microsoft Visual C++ 2015-2022 Redistributable (x64)', 'Microsoft Corporation', 0.02, '2025-04-03', 'msi'),
    p('Spotify', 'Spotify AB', null, null, 'store'),
  ];
}

/* ---------- Simulated scan ---------- */
type MNode = { name: string; size: number; files: number; kind: 0 | 1 | 2; children?: MNode[] };
const TREE: MNode = {
  name: 'C:\\', size: g(446.8), files: 1429742, kind: 0, children: [
    { name: 'Users', size: g(248.2), files: 1050000, kind: 0, children: [
      { name: 'alex', size: g(83.5), files: 299000, kind: 0, children: [
        { name: 'AppData', size: g(61), files: 200000, kind: 0, children: [
          { name: 'Local', size: g(58), files: 180000, kind: 0, children: [
            { name: 'Docker', size: g(10.6), files: 40, kind: 0 },
            { name: 'npm-cache', size: g(4.0), files: 42582, kind: 0 },
            { name: 'Packages', size: g(13.3), files: 60000, kind: 0 },
          ] },
        ] },
        { name: 'Desktop', size: g(12), files: 50000, kind: 0 },
      ] },
      { name: 'sam', size: g(164.3), files: 720000, kind: 0 },
      { name: 'Public', size: g(0.4), files: 31000, kind: 0 },
    ] },
    { name: 'Windows', size: g(41.6), files: 300000, kind: 0 },
    { name: 'Program Files', size: g(41.1), files: 150000, kind: 0 },
    { name: 'Riot Games', size: g(33.7), files: 20000, kind: 0 },
    { name: 'Program Files (x86)', size: g(27.3), files: 90000, kind: 0 },
    { name: 'pagefile.sys', size: g(19.25), files: 1, kind: 1 },
    { name: 'hiberfil.sys', size: g(12.73), files: 1, kind: 1 },
    { name: 'ProgramData', size: g(10.6), files: 12000, kind: 0 },
    { name: 'XboxGames', size: g(8.0), files: 9000, kind: 0 },
    { name: 'Tools', size: g(4.0), files: 30000, kind: 0 },
    { name: '$Recycle.Bin', size: g(0.3), files: 17, kind: 0 },
    { name: '', size: 20 * MB, files: 30, kind: 2 },
  ],
};
let scanned = false;
let cancelled = false;
export async function scanView(path: number[]): Promise<NodeView | null> {
  if (!scanned) return null;
  let n = TREE;
  const crumbs = ['C:\\'];
  let full = 'C:\\';
  for (const i of path) {
    const c = n.children?.[i];
    if (!c) return null;
    n = c;
    crumbs.push(c.name);
    full += (full.endsWith('\\') ? '' : '\\') + c.name;
  }
  const children: ChildView[] = (n.children ?? []).map((c, i) => ({ index: i, name: c.name, size: c.size, files: c.files, kind: c.kind, denied: false, expandable: !!c.children?.length }));
  return { path: full, name: n.name, size: n.size, files: n.files, crumbs, children };
}
export function scanCancel() { cancelled = true; }
export async function scanStart(root: string, onProgress: (p: ScanProgress) => void, onDone: (s: ScanSummary) => void): Promise<() => void> {
  cancelled = false;
  let ms = 0;
  const t = window.setInterval(() => {
    ms += 250;
    const f = Math.min(1, ms / 4000);
    onProgress({ root, files: Math.round(1429742 * f), bytes: Math.round(TREE.size * f), dirs: Math.round(310400 * f), denied: Math.round(154 * f), elapsedMs: ms });
    if (f >= 1 || cancelled) {
      window.clearInterval(t);
      scanned = !cancelled;
      onDone({ root, size: TREE.size, files: 1429742, dirs: 310400, denied: 154, elapsedMs: ms, finishedAt: Date.now() / 1000, cancelled });
    }
  }, 250);
  return () => window.clearInterval(t);
}

/* ---------- Simulated recipes, leftovers and actions ---------- */
export async function recipes(): Promise<RecipeInfo[]> {
  const r = (id: string, admin = false): RecipeInfo => ({ id, icon: 'folder', risk: 'bajo', close: [], custom: false, steps: [{ op: 'exec', admin, optional: false, paths: [] }] });
  return [r('temp'), r('npm'), r('pip'), r('browsers'), r('nodemods'), r('recycle'), r('docker', true), r('wsl', true), r('hiber', true), r('wer', true), r('wu', true), r('dism', true), r('windowsold'), r('quarantine', true)];
}

export async function leftovers(p: ProgramInfo): Promise<Leftover[]> {
  const l = (id: string, kind: Leftover['kind'], target: string, conf: Leftover['conf'], scope: Leftover['scope'], why: Leftover['why'], size: number | null = null): Leftover =>
    ({ id, kind, target, extra: '', size, conf, scope, why });
  return [
    l('f0', 'file', p.location || 'C:\\Program Files\\' + p.name, 'seguro', 'machine', 'install', 120 * MB),
    l('f1', 'file', 'C:\\Users\\alex\\AppData\\Roaming\\' + p.name, 'seguro', 'user', 'name', 35 * MB),
    l('v2', 'file', 'C:\\ProgramData\\' + (p.publisher.split(' ')[0] || 'Vendor'), 'compartido', 'machine', 'vendor'),
    l('r3', 'reg', 'HKCU\\Software\\' + p.name, 'seguro', 'user', 'name'),
    l('r4', 'reg', 'HKLM\\SOFTWARE\\' + p.name, 'seguro', 'machine', 'name'),
    l('t5', 'task', '\\' + p.name + 'Update', 'revisar', 'machine', 'name'),
    l('l6', 'lnk', 'C:\\Users\\alex\\Desktop\\' + p.name + '.lnk', 'seguro', 'user', 'shortcut'),
  ];
}

const wait = (ms: number) => new Promise(r => window.setTimeout(r, ms));
export async function runAction(kind: string, _args: unknown, onLine: (l: ConsoleLine) => void): Promise<ActionResult> {
  onLine({ text: '[sample] ' + kind, k: 'cmd' });
  await wait(500);
  onLine({ text: 'Sample data: nothing on this PC is changed.', k: 'dim' });
  await wait(500);
  if (kind === 'close') return { ok: true, data: { remaining: [] } };
  if (kind === 'recipe') return { ok: true, data: { freed: 512 * MB } };
  if (kind === 'uninstall') return { ok: true, data: { removed: true } };
  if (kind === 'leftovers') return { ok: true, data: { batch: 'demo', machine: true } };
  if (kind === 'startup') return { ok: true, data: { prev: true } };
  if (kind === 'service') return { ok: true, data: { prev: 'auto' } };
  return { ok: true, data: null };
}
