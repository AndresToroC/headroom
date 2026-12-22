// Safety rules and local (offline) knowledge base. Anything not recognized can be explained with AI.
// Whatever is locked here can never be closed, disabled or uninstalled from Headroom.
import type { Cat, ProcGroup, ProgramInfo, Risk, ServiceInfo, StartupEntry } from './types';

/* ---------- Processes ---------- */
export type LockReason = 'critical' | 'av' | 'svchost' | 'shell' | 'self';

const CRITICAL = new Set([
  'system', 'registry', 'smss.exe', 'csrss.exe', 'wininit.exe', 'winlogon.exe', 'services.exe', 'lsass.exe', 'lsaiso.exe',
  'memory compression', 'secure system', 'fontdrvhost.exe', 'dwm.exe', 'sgrmbroker.exe', 'msmpeng.exe', 'nissrv.exe',
  'mpdefendercoreservice.exe', 'securityhealthservice.exe', 'mssense.exe', 'wudfhost.exe', 'audiodg.exe', 'spoolsv.exe',
]);
// Same rule as the Rust core (ops.rs): any ep*service.exe is locked, on purpose, so an unknown antivirus service fails safe
// (this also locks harmless names such as EpsonService.exe; locking too much is the safe side)
const AV = /^(ep.*service|epconsole|bdredline|bdservicehost|bdagent|vsserv|bdntwrk|updatesrv)\.exe$/i;

export function procLock(g: ProcGroup): LockReason | null {
  const exe = g.exe.toLowerCase();
  if (exe === 'headroom.exe') return 'self';
  if (exe === 'svchost.exe') return 'svchost';
  if (CRITICAL.has(exe)) return 'critical';
  if (AV.test(exe) || /bitdefender/i.test(g.company)) return 'av';
  if (exe === 'explorer.exe') return 'shell';
  return null;
}

export const isWsl = (g: ProcGroup) => /^vmmem(wsl)?$/i.test(g.exe.replace(/\.exe$/i, ''));

/* ---------- Startup ---------- */
export type StartupNote = 'onedrive' | 'docker' | 'razer' | 'steelseries' | 'riot' | 'steam' | 'epic' | 'anydesk' | 'teams' | 'edge';
export interface StartupKb { locked?: 'security' | 'av'; warn?: 'vanguard' | 'vpn'; note?: StartupNote }

export function startupKb(e: StartupEntry): StartupKb {
  const s = (e.name + ' ' + e.path + ' ' + e.publisher).toLowerCase();
  if (/securityhealth|windows security/.test(s)) return { locked: 'security' };
  if (/bitdefender|windows defender/.test(s)) return { locked: 'av' };
  if (/vanguard|vgtray/.test(s)) return { warn: 'vanguard' };
  if (/appgate|wireguard|globalprotect|forticlient|anyconnect/.test(s)) return { warn: 'vpn' };
  if (/onedrive/.test(s)) return { note: 'onedrive' };
  if (/docker/.test(s)) return { note: 'docker' };
  if (/razer/.test(s)) return { note: 'razer' };
  if (/steelseries/.test(s)) return { note: 'steelseries' };
  if (/riot client/.test(s)) return { note: 'riot' };
  if (/steam/.test(s)) return { note: 'steam' };
  if (/epic games/.test(s)) return { note: 'epic' };
  if (/anydesk/.test(s)) return { note: 'anydesk' };
  if (/teams/.test(s)) return { note: 'teams' };
  if (/msedge|microsoft edge/.test(s)) return { note: 'edge' };
  return {};
}

/* ---------- Services ---------- */
export interface ServiceKb { locked?: 'av' | 'defender'; keep?: 'office' | 'wsl'; warn?: 'anticheat' | 'vpn'; note?: 'anydesk' | 'updater' }
// 'headroomhelper' is this app's own service; it shares the 'defender' reason (a locked system service) for now
const DEFENDER = new Set(['windefend', 'wdnissvc', 'sense', 'mdcoresvc', 'securityhealthservice', 'wscsvc', 'mpssvc', 'headroomhelper']);

export function serviceKb(v: ServiceInfo): ServiceKb {
  const n = v.name.toLowerCase();
  if (/bitdefender/i.test(v.company) || /^ep.*service$|^epredline$/i.test(v.name)) return { locked: 'av' };
  if (DEFENDER.has(n)) return { locked: 'defender' };
  if (n === 'clicktorunsvc') return { keep: 'office' };
  if (n === 'wslservice') return { keep: 'wsl' };
  if (n === 'vgc' || /anti-?cheat|easyanticheat|battleye/i.test(v.display)) return { warn: 'anticheat' };
  if (/wireguard|appgate|globalprotect|forti|anyconnect/i.test(v.name + v.display)) return { warn: 'vpn' };
  if (n === 'anydesk') return { note: 'anydesk' };
  if (/update|updater/i.test(v.display)) return { note: 'updater' };
  return {};
}

/* ---------- Programs ---------- */
export function programKb(p: ProgramInfo): { protected?: 'av' | 'windows'; shared?: boolean } {
  const n = p.name;
  if (/bitdefender/i.test(n) || /bitdefender/i.test(p.publisher)) return { protected: 'av' };
  if (/^microsoft edge$|webview2 runtime|^microsoft edge update$|windows security|microsoft defender/i.test(n)) return { protected: 'windows' };
  if (/visual c\+\+.*redistributable|^microsoft \.net|\.net (runtime|desktop runtime|sdk|framework)|asp\.net core|windows (software development kit|sdk)|directx|update health tools|epic online services|gameinput|vulkan run ?time|physx|webview2/i.test(n)) return { shared: true };
  return {};
}

/* ---------- Process knowledge base ("What is this?") ---------- */
export type ProcNote =
  | 'webview2' | 'wsl' | 'browser' | 'vscode' | 'docker' | 'teams' | 'onedrive' | 'discord' | 'spotify' | 'steam'
  | 'riot' | 'razer' | 'search' | 'phone' | 'widgets' | 'anydesk' | 'node' | 'java' | 'python';
const PROC_KB: [RegExp, ProcNote][] = [
  [/^msedgewebview2\.exe$/, 'webview2'],
  [/^vmmem(wsl)?(\.exe)?$|^wslservice\.exe$|^wslhost\.exe$/, 'wsl'],
  [/^(chrome|msedge|firefox|brave|opera|vivaldi)\.exe$/, 'browser'],
  [/^code\.exe$/, 'vscode'],
  [/^(docker desktop|com\.docker\.[a-z.]+|docker)\.exe$/, 'docker'],
  [/^(ms-)?teams\.exe$/, 'teams'],
  [/^onedrive\.exe$/, 'onedrive'],
  [/^discord\.exe$/, 'discord'],
  [/^spotify\.exe$/, 'spotify'],
  [/^steam(webhelper|service)?\.exe$/, 'steam'],
  [/^(riotclient\w*|vgtray|valorant\w*)\.exe$/, 'riot'],
  [/^razer\w*\.exe$/, 'razer'],
  [/^search(host|indexer|app)\.exe$/, 'search'],
  [/^phoneexperiencehost\.exe$/, 'phone'],
  [/^widgets?(service|board)?\.exe$/, 'widgets'],
  [/^anydesk\.exe$/, 'anydesk'],
  [/^node\.exe$/, 'node'],
  [/^javaw?\.exe$/, 'java'],
  [/^pythonw?\d*\.exe$/, 'python'],
];
export function procKb(g: ProcGroup): ProcNote | null {
  const exe = g.exe.toLowerCase();
  for (const [re, note] of PROC_KB) if (re.test(exe)) return note;
  return null;
}

/* ---------- Cleanup recipes ---------- */
export interface RecipeMeta { icon: string; risk: Risk; admin: boolean; close: string[]; verb: 'clean' | 'compact' | 'empty' | 'disable' }
export const RECIPES: Record<string, RecipeMeta> = {
  temp: { icon: 'folder', risk: 'bajo', admin: false, close: [], verb: 'clean' },
  docker: { icon: 'layers', risk: 'medio', admin: true, close: ['Docker Desktop', 'WSL'], verb: 'compact' },
  wsl: { icon: 'layers', risk: 'medio', admin: true, close: ['WSL'], verb: 'compact' },
  hiber: { icon: 'power', risk: 'medio', admin: true, close: [], verb: 'disable' },
  npm: { icon: 'box', risk: 'bajo', admin: false, close: [], verb: 'clean' },
  pip: { icon: 'box', risk: 'bajo', admin: false, close: [], verb: 'clean' },
  browsers: { icon: 'globe', risk: 'bajo', admin: false, close: [], verb: 'clean' },
  nodemods: { icon: 'code', risk: 'revisar', admin: false, close: [], verb: 'clean' },
  wer: { icon: 'warn', risk: 'bajo', admin: true, close: [], verb: 'clean' },
  wu: { icon: 'refresh', risk: 'bajo', admin: true, close: [], verb: 'clean' },
  recycle: { icon: 'trash', risk: 'revisar', admin: false, close: [], verb: 'empty' },
  windowsold: { icon: 'history', risk: 'medio', admin: false, close: [], verb: 'clean' },
  dism: { icon: 'refresh', risk: 'bajo', admin: true, close: [], verb: 'clean' },
  quarantine: { icon: 'lock', risk: 'revisar', admin: true, close: [], verb: 'empty' },
};

/* ---------- Disk map colors ---------- */
export function classify(name: string, kind: number, depth: number, parent = ''): Cat {
  if (kind === 2) return 'files';
  const n = name.toLowerCase();
  if (depth === 1 && parent.toLowerCase() === 'users' && kind === 0) return 'user';
  if (/\.(vhdx|vhd|vmdk)$/.test(n) || n === 'docker' || n === 'wsl') return 'virt';
  if (/^(pagefile|hiberfil|swapfile)\.sys$/.test(n)) return 'sys';
  if (/^(temp|tmp|npm-cache|cache|code cache|gpucache|crashdumps|node_modules|\$recycle\.bin|windows\.old)$/.test(n)) return 'junk';
  if (/riot games|steam|steamapps|epic games|xboxgames|ubisoft|battle\.net|gog games|^games$/.test(n)) return 'games';
  if (depth === 0) {
    if (n === 'windows') return 'sys';
    if (n === 'users') return 'user';
    if (/^program files|^programdata$/.test(n)) return 'apps';
  }
  if (/^(appdata|packages|program files.*|programdata)$/.test(n)) return 'apps';
  return 'folder';
}
