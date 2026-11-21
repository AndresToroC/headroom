// Headroom: main UI. Every action shows its preview, runs on confirmation and is recorded in the activity log.
import { useEffect, useMemo, useRef, useState } from 'react';
import { DICTS, I18nCtx, detectLang, fill, makeFmt } from './i18n';
import { StoreCtx, type ListName, type Loadable, type ScanState, type Store } from './store';
import * as api from './api';
import { Icon, Pill, Toasts, cx, sum } from './ui';
import { ExplainDialog, FlowDialog, UninstallDialog, type ExplainItem, type Flow, type LogDraft } from './dialogs';
import { closeFlow, customRecipeFlow, recipeFlow, serviceFlow, startupFlow, undoFlow, type FlowCtx } from './flows';
import { procLock, programKb, serviceKb, startupKb } from './kb';
import { applyWindowTheme, saveSettings } from './settings';
import { Overview } from './pages/Overview';
import { DiskPage } from './pages/Disk';
import { MemoryPage } from './pages/Memory';
import { StartupPage } from './pages/Startup';
import { ProgramsPage } from './pages/Programs';
import { LogPage } from './pages/Log';
import { SettingsPage } from './pages/Settings';
import type {
  Drive, HelperStatus, Junk, LogEntry, Page, ProcGroup, ProcSnapshot, ProgramInfo, RecipeInfo, ServiceInfo, Settings, StartupEntry, SystemInfo, Toast,
} from './types';

let uidN = 100;
const uid = () => ++uidN;
const GB = 1024 ** 3;
/** What gets saved to %APPDATA%\Headroom\log.json; app start and measurements only live in the session */
const PERSIST = (k: LogEntry['kind']) => k !== 'start' && k !== 'measure';

function useLoadable<T>(load: () => Promise<T[]>) {
  const [state, setState] = useState<Loadable<T>>({ data: null, busy: false });
  const started = useRef(false);
  const run = (force = false) => {
    if (started.current && !force) return;
    started.current = true;
    setState(s => ({ ...s, busy: true, error: undefined }));
    load().then(data => setState({ data, busy: false }), e => setState(s => ({ ...s, busy: false, error: String(e) })));
  };
  return [state, run] as const;
}

export function App({ initialSettings, sys }: { initialSettings: Settings; sys: SystemInfo }) {
  /* ---------- Language and theme ---------- */
  const [settings, setSettings] = useState<Settings>(initialSettings);
  const detected = useMemo(() => detectLang(sys.locales), [sys]);
  const lang = settings.language === 'auto' ? detected : settings.language;
  const d = DICTS[lang];
  const f = useMemo(() => makeFmt(d), [d]);
  const i18n = useMemo(() => ({ d, f, lang }), [d, f, lang]);
  useEffect(() => { document.documentElement.lang = lang; }, [lang]);
  useEffect(() => {
    const r = document.documentElement;
    if (settings.theme === 'system') r.removeAttribute('data-theme'); else r.setAttribute('data-theme', settings.theme);
    applyWindowTheme(settings.theme);
  }, [settings.theme]);
  const updateSettings = (p: Partial<Settings>) => {
    const next = { ...settings, ...p };
    setSettings(next);
    saveSettings(next);
  };

  /* ---------- State ---------- */
  const [page, setPage] = useState<Page>('resumen');
  const [snap, setSnap] = useState<ProcSnapshot | null>(null);
  const [ramHist, setRamHist] = useState<number[]>([]);
  const [hidden, setHidden] = useState(document.hidden);
  const [users, setUsers] = useState<Record<string, string>>({});
  const [drives, setDrives] = useState<Drive[]>([]);
  const [driveMount, setDriveMount] = useState('');
  const [scan, setScan] = useState<ScanState>({ state: 'idle', root: '', admin: false, progress: null, summary: null });
  const [scanVersion, setScanVersion] = useState(0);
  const [junk, setJunk] = useState<Loadable<Junk>>({ data: null, busy: false });
  const [recipes, setRecipes] = useState<RecipeInfo[]>([]);
  const [startup, loadStartup] = useLoadable<StartupEntry>(api.startupEntries);
  const [services, loadServices] = useLoadable<ServiceInfo>(api.servicesList);
  const [programs, loadPrograms] = useLoadable<ProgramInfo>(api.programsList);
  const [log, setLog] = useState<LogEntry[]>([]);
  const [helper, setHelper] = useState<(HelperStatus & { busy?: boolean }) | null>(null);
  const [aiOn, setAiOn] = useState(false);
  const [flow, setFlow] = useState<Flow | null>(null);
  const [uninstall, setUninstall] = useState<{ key: number; p: ProgramInfo } | null>(null);
  const [explainItem, setExplainItem] = useState<{ key: number; item: ExplainItem } | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [allSessions, setAllSessions] = useState(false);
  const contentRef = useRef<HTMLElement>(null);

  const addLog = (e: LogDraft) => {
    const entry: LogEntry = { id: Date.now() * 100 + (uid() % 100), at: Date.now(), ...e };
    setLog(l => [entry, ...l]);
    if (PERSIST(entry.kind)) api.logAdd(entry).catch(() => { /* stays in the session */ });
  };
  const markUndone = (id: number) => setLog(l => l.map(x => (x.id === id ? { ...x, undone: true } : x)));

  // Memory: sample every 3 s, only while the window is visible
  useEffect(() => {
    let alive = true;
    const sample = () => {
      if (document.hidden) return;
      api.processes().then(s => {
        if (!alive) return;
        setSnap(s);
        setRamHist(h => [...h.slice(-29), (s.total - s.available) / GB]);
      }).catch(() => { /* retried on the next cycle */ });
    };
    const onVis = () => { setHidden(document.hidden); if (!document.hidden) sample(); };
    document.addEventListener('visibilitychange', onVis);
    sample();
    const t = window.setInterval(sample, 3000);
    return () => { alive = false; window.clearInterval(t); document.removeEventListener('visibilitychange', onVis); };
  }, []);

  // Helper service: status on open and every minute while the window is visible
  const refreshHelper = () => api.helperStatus().then(h => setHelper(h)).catch(() => setHelper({ installed: false, running: false, version: '', perMachine: false }));
  useEffect(() => {
    refreshHelper();
    const t = window.setInterval(() => { if (!document.hidden) refreshHelper(); }, 60000);
    return () => window.clearInterval(t);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const installHelper = () => {
    setHelper(h => (h ? { ...h, busy: true } : h));
    api.helperInstall().then(
      () => { toast(d.set.installed, { icon: 'shield' }); addLog({ kind: 'helper', ok: true }); refreshHelper(); },
      e => { toast(fill(d.set.installFail, { x: String(e) }), { icon: 'warn', tone: 'warn' }); refreshHelper(); },
    );
  };

  // Users from other sessions: only with the toggle on and the helper service running
  useEffect(() => {
    if (!allSessions || !helper?.running) return;
    let alive = true;
    const load = () => { if (!document.hidden) api.processUsers().then(u => { if (alive) setUsers(u); }).catch(() => {}); };
    load();
    const t = window.setInterval(load, 10000);
    return () => { alive = false; window.clearInterval(t); };
  }, [allSessions, helper?.running]);

  // On open: drives, known junk, recipes, startup, saved activity log and AI status
  const measureJunk = () => {
    setJunk(j => ({ ...j, busy: true, error: undefined }));
    api.junk().then(data => {
      setJunk({ data, busy: false });
      const found = data.filter(x => x.found && x.reclaim > 0);
      addLog({ kind: 'measure', count: found.length, size: sum(found, x => x.reclaim) });
    }, e => setJunk(j => ({ ...j, busy: false, error: String(e) })));
  };
  const refreshDrives = () => { api.drives().then(setDrives).catch(() => {}); };
  useEffect(() => {
    addLog({ kind: 'start' });
    api.drives().then(list => {
      setDrives(list);
      const sysDrive = list.find(x => /^c:/i.test(x.mount)) ?? list[0];
      if (sysDrive) setDriveMount(sysDrive.mount);
    }).catch(() => { /* no drives */ });
    measureJunk();
    loadStartup();
    api.recipesList().then(setRecipes).catch(() => {});
    api.aiStatus().then(setAiOn).catch(() => {});
    api.logList().then(saved => setLog(l => [...l, ...saved.filter(s => !l.some(x => x.id === s.id))].sort((a, b) => b.at - a.at))).catch(() => {});
    if (api.live()) api.scanSummary().then(s => { if (s) { setScan({ state: 'done', root: s.root, admin: false, progress: null, summary: s }); setScanVersion(v => v + 1); } });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { if (contentRef.current) contentRef.current.scrollTop = 0; }, [page]);

  const drive = drives.find(x => x.mount === driveMount) ?? null;
  const stopListen = useRef<(() => void) | null>(null);
  const startScan = () => {
    if (!drive || scan.state === 'running') return;
    const root = drive.mount;
    const admin = !!helper?.running;
    setScan({ state: 'running', root, admin, progress: null, summary: null });
    api.scanStart(root, admin,
      p => setScan(s => (s.state === 'running' ? { ...s, progress: p } : s)),
      (sm, usedAdmin) => {
        setScan({ state: 'done', root, admin: usedAdmin, progress: null, summary: sm });
        setScanVersion(v => v + 1);
        addLog(sm.cancelled ? { kind: 'scanCancel', root } : { kind: 'scan', root, files: sm.files, size: sm.size, ms: sm.elapsedMs, denied: sm.denied, admin: usedAdmin });
        if (!sm.cancelled) measureJunk();
        refreshDrives();
      },
    ).then(stop => { stopListen.current = stop; }, e => setScan({ state: 'idle', root, admin, progress: null, summary: null, error: String(e) }));
  };
  const cancelScan = () => { api.scanCancel(); };
  useEffect(() => () => stopListen.current?.(), []);

  /* ---------- Toasts ---------- */
  const dismiss = (id: number) => setToasts(t => t.filter(x => x.id !== id));
  const toast = (msg: string, opts: Partial<Toast> = {}) => {
    const id = uid();
    setToasts(t => [...t.slice(-2), { id, msg, ...opts }]);
    window.setTimeout(() => dismiss(id), 6000);
  };
  const lockedInfo = (name: string, why: string) => toast(name + ': ' + why, { icon: 'lock', tone: 'warn' });

  /* ---------- Actions ---------- */
  const reload = (w: ListName) => (w === 'startup' ? loadStartup(true) : w === 'services' ? loadServices(true) : loadPrograms(true));
  const ctx: FlowCtx = { d, f, uid, recipes, measureJunk, refreshDrives, reload, markUndone };
  const open = (fl: Flow | null) => { if (fl) setFlow(fl); };

  const previewRecipe = (j: Junk) => open(recipeFlow(ctx, j));
  const previewCustom = (r: RecipeInfo) => open(customRecipeFlow(ctx, r));
  const previewClose = (g: ProcGroup) => {
    const lock = procLock(g);
    if (lock) { lockedInfo(g.name, d.mem.lock[lock]); return; }
    open(closeFlow(ctx, g, snap ? g.session === snap.session : true));
  };
  const previewStartup = (e: StartupEntry, group?: StartupEntry[]) => {
    const kb = startupKb(e);
    if (kb.locked) { lockedInfo(e.name, d.st.kb[kb.locked]); return; }
    open(startupFlow(ctx, e, group ?? [e]));
  };
  const previewService = (s: ServiceInfo) => {
    const kb = serviceKb(s);
    if (kb.locked) { lockedInfo(s.display, d.st.svcKb[kb.locked]); return; }
    open(serviceFlow(ctx, s));
  };
  const previewUninstall = (p: ProgramInfo) => {
    const kb = programKb(p);
    if (kb.protected) { lockedInfo(p.name, d.pg.kbProtected[kb.protected]); return; }
    setUninstall({ key: uid(), p });
  };
  const previewUndo = (e: LogEntry) => open(undoFlow(ctx, e));
  const explain = (item: ExplainItem) => setExplainItem({ key: uid(), item });

  const store: Store = {
    sys, me: sys.user || 'alex', live: api.live(), snap, ramHist, hidden, users,
    drives, drive, setDriveMount, refreshDrives, scan, scanVersion, startScan, cancelScan,
    junk, measureJunk, recipes, startup, services, programs,
    ensure: w => (w === 'startup' ? loadStartup() : w === 'services' ? loadServices() : loadPrograms()),
    reload, log, addLog, helper, installHelper, aiOn, setAiOn, allSessions, setAllSessions, go: setPage,
    previewRecipe, previewCustom, previewClose, previewStartup, previewService, previewUninstall, previewUndo, explain,
    lockedInfo, toast, settings, updateSettings, detected,
  };

  /* ---------- Navigation ---------- */
  const usedPct = drive ? (drive.total - drive.free) / drive.total * 100 : null;
  const ramPct = snap ? (snap.total - snap.available) / snap.total * 100 : null;
  const startupOn = startup.data ? startup.data.filter(x => x.enabled).length : null;
  const nav: ({ id: Page; label: string; icon: string; meta?: string | null; bad?: boolean } | null)[] = [
    { id: 'resumen', label: d.nav.overview, icon: 'home' },
    { id: 'disco', label: d.nav.disk, icon: 'disk', meta: usedPct == null ? null : f.pct(usedPct), bad: (usedPct ?? 0) >= 90 },
    { id: 'memoria', label: d.nav.memory, icon: 'memory', meta: ramPct == null ? null : f.pct(ramPct) },
    { id: 'inicio', label: d.nav.startup, icon: 'power', meta: startupOn == null ? null : String(startupOn) },
    { id: 'programas', label: d.nav.programs, icon: 'apps', meta: programs.data ? String(programs.data.length) : null },
    null,
    { id: 'registro', label: d.nav.log, icon: 'history', meta: String(log.length) },
  ];
  const helperDot = helper?.running ? 'on' : helper?.installed ? 'warn' : 'off';
  const helperTxt = helper?.running ? d.shell.helperOn : helper?.installed ? d.shell.helperStopped : d.shell.helperOff;

  return (
    <I18nCtx.Provider value={i18n}>
      <StoreCtx.Provider value={store}>
        <div className="shell">
          <nav className="nav" aria-label={d.nav.sections}>
            {nav.map((n, i) => n === null
              ? <div className="nav-sep" key={'sep' + i} />
              : (
                <button type="button" key={n.id} className="nav-item" aria-current={page === n.id ? 'page' : undefined} onClick={() => setPage(n.id)} title={n.label}>
                  <Icon name={n.icon} /><span className="lbl">{n.label}</span>{n.meta && <span className={cx('meta', n.bad && 'bad')}>{n.meta}</span>}
                </button>
              ))}
            <div className="nav-bottom">
              <button type="button" className="nav-item" aria-current={page === 'config' ? 'page' : undefined} onClick={() => setPage('config')} title={d.nav.settings}>
                <Icon name="settings" /><span className="lbl">{d.nav.settings}</span>
              </button>
              <div className="nav-foot">
                <button type="button" className="row nowrap link-like" onClick={() => setPage('config')} title={helperTxt}>
                  <span className={cx('dot', helperDot)} /><span className="txt">{helperTxt}</span>
                </button>
                <div className="txt">{fill(d.shell.userLine, { user: store.me, session: snap?.session ?? sys.session })}</div>
                {!api.live() && <div className="txt"><Pill tone="accent">{d.shell.example}</Pill></div>}
              </div>
            </div>
          </nav>
          <main className="content" ref={contentRef}>
            {page === 'resumen' && <Overview />}
            {page === 'disco' && <DiskPage />}
            {page === 'memoria' && <MemoryPage />}
            {page === 'inicio' && <StartupPage />}
            {page === 'programas' && <ProgramsPage />}
            {page === 'registro' && <LogPage />}
            {page === 'config' && <SettingsPage />}
          </main>
        </div>
        {flow && <FlowDialog key={flow.key} flow={flow} onClose={() => setFlow(null)} onNext={setFlow} />}
        {uninstall && <UninstallDialog key={uninstall.key} p={uninstall.p} onClose={() => setUninstall(null)} />}
        {explainItem && <ExplainDialog key={explainItem.key} item={explainItem.item} onClose={() => setExplainItem(null)} />}
        <Toasts items={toasts} dismiss={dismiss} />
      </StoreCtx.Provider>
    </I18nCtx.Provider>
  );
}
