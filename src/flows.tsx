// Each action as a flow: what the preview shows, what must be confirmed, what it runs and what it leaves in the activity log.
import { fill, type Fmt } from './i18n';
import * as api from './api';
import { CloseBody, CustomRecipeBody, PathPicker, RecipeBody, ServiceBody, StartupBody, errText, type Flow, type LogDraft, type Outcome } from './dialogs';
import { Facts, Note } from './ui';
import { RECIPES, isWsl } from './kb';
import { logTitle } from './logtext';
import type { Dict } from './locales/es';
import type { Junk, LogEntry, ProcGroup, RecipeInfo, ServiceInfo, StartupEntry } from './types';

export interface FlowCtx {
  d: Dict;
  f: Fmt;
  uid: () => number;
  recipes: RecipeInfo[];
  measureJunk: () => void;
  refreshDrives: () => void;
  reload: (w: 'startup' | 'services' | 'programs') => void;
  markUndone: (id: number) => void;
}

const fail = (d: Dict, error: unknown, log?: LogDraft): Outcome => ({ tone: 'bad', title: d.fl.failed, sub: errText(d, error), log });

/* ---------- Recipes ---------- */
export function recipeFlow(c: FlowCtx, j: Junk): Flow | null {
  const { d, f } = c;
  const meta = RECIPES[j.id];
  if (!meta) return null;
  const r = c.recipes.find(x => x.id === j.id);
  const admin = r ? r.steps.some(x => x.admin) : meta.admin;
  const close = j.id === 'browsers' ? j.details.map(x => x.label) : meta.close;
  const acks: string[] = [];
  if (close.length) acks.push(fill(d.fl.ackClose, { apps: f.list(close) }));
  if (j.id === 'recycle') acks.push(d.fl.ackRecycle);
  if (j.id === 'quarantine') acks.push(d.fl.ackQuarantine);
  if (j.id === 'hiber') acks.push(d.fl.ackHiber);
  if (j.id === 'dism') acks.push(d.fl.ackDism);
  const nm = j.id === 'nodemods';
  return {
    key: c.uid(),
    title: fill(d.fl.title, { verb: d.dk.verbs[meta.verb], name: d.rec[j.id].name }),
    confirmLabel: admin ? d.fl.runAdmin : d.fl.runClean,
    admin,
    acks,
    init: { sel: [] as string[] },
    ready: form => !nm || form.sel.length > 0,
    body: (form, set) => <>
      <RecipeBody j={j} recipe={r} />
      {nm && <PathPicker items={j.details} sel={form.sel} onChange={sel => set({ sel })} />}
    </>,
    run: async (form, line) => {
      // Approved paths: checked folders (node_modules) or detected virtual disks (Docker, WSL)
      const paths: string[] = nm ? form.sel : j.id === 'docker' || j.id === 'wsl' ? j.paths : [];
      const res = await api.runAction('recipe', { id: j.id, paths, confirm: false }, line);
      c.measureJunk();
      c.refreshDrives();
      const freed = res.ok ? Number(res.data?.freed ?? 0) : 0;
      const log: LogDraft = { kind: 'recipe', name: j.id, ok: res.ok, size: freed, admin, error: res.ok ? undefined : errText(d, res.error) };
      if (!res.ok) return fail(d, res.error, log);
      return { title: freed > 0 ? fill(d.fl.freed, { x: f.size(freed) }) : d.fl.doneNoSize, sub: d.fl.doneSub, log };
    },
  };
}

export function customRecipeFlow(c: FlowCtx, r: RecipeInfo): Flow {
  const { d } = c;
  const admin = r.steps.some(x => x.admin);
  const name = r.name || r.id;
  return {
    key: c.uid(),
    title: name,
    confirmLabel: admin ? d.fl.runAdmin : d.fl.runClean,
    admin,
    // Explicit confirmation is required every time
    acks: [d.fl.ackCustom],
    body: () => <CustomRecipeBody r={r} />,
    run: async (_form, line) => {
      const res = await api.runAction('recipe', { id: r.id, paths: [], confirm: true }, line);
      c.measureJunk();
      c.refreshDrives();
      const freed = res.ok ? Number(res.data?.freed ?? 0) : 0;
      const log: LogDraft = { kind: 'recipe', name, ok: res.ok, size: freed, admin, error: res.ok ? undefined : errText(d, res.error) };
      if (!res.ok) return fail(d, res.error, log);
      return { title: freed > 0 ? fill(d.fl.freed, { x: c.f.size(freed) }) : d.fl.doneNoSize, sub: d.fl.doneSub, log };
    },
  };
}

/* ---------- Close apps ---------- */
export function killFlow(c: FlowCtx, g: ProcGroup, pids: number[], admin: boolean): Flow {
  const { d, f } = c;
  return {
    key: c.uid(),
    title: fill(d.fl.forceTitle, { x: g.name }),
    confirmLabel: d.fl.forceBtn,
    admin,
    acks: [d.fl.ackForce],
    body: () => <CloseBody g={g} pids={pids} force />,
    run: async (_form, line) => {
      const res = await api.runAction('kill', { pids, exe: g.exe }, line);
      const failed: number[] = res.ok ? res.data?.failed ?? [] : pids;
      const log: LogDraft = { kind: 'kill', name: g.name, ok: res.ok && failed.length === 0, count: pids.length - failed.length, admin, error: res.ok ? undefined : errText(d, res.error) };
      if (!res.ok) return fail(d, res.error, log);
      if (failed.length) return { tone: 'warn', title: fill(d.fl.killFailed, { n: failed.length, procs: f.pl(d.pl.proc, failed.length) }), log };
      return { title: fill(d.fl.killed, { x: g.name }), log };
    },
  };
}

export function closeFlow(c: FlowCtx, g: ProcGroup, mine: boolean): Flow {
  const { d, f } = c;
  const pids = g.kids.map(k => k.pid);
  // Another session: its windows are not reachable from here; it is closed through the helper service
  if (!mine) return killFlow(c, g, pids, true);
  if (isWsl(g)) {
    return {
      key: c.uid(),
      title: fill(d.fl.tShutdown, { x: g.name }),
      confirmLabel: d.mem.shutdownWsl,
      admin: false,
      acks: [fill(d.fl.ackClose, { apps: 'WSL · Docker' })],
      body: () => <CloseBody g={g} />,
      run: async (_form, line) => {
        const res = await api.runAction('close', { wsl: true }, line);
        const log: LogDraft = { kind: 'close', name: g.name, ok: res.ok, count: g.procs, error: res.ok ? undefined : errText(d, res.error) };
        if (!res.ok) return fail(d, res.error, log);
        return { title: d.fl.wslDone, log };
      },
    };
  }
  return {
    key: c.uid(),
    title: fill(d.fl.tClose, { x: g.name }),
    confirmLabel: fill(d.fl.closeN, { n: g.procs, procs: f.pl(d.pl.proc, g.procs) }),
    admin: false,
    body: () => <CloseBody g={g} />,
    run: async (_form, line) => {
      const res = await api.runAction('close', { pids }, line);
      if (!res.ok) return fail(d, res.error, { kind: 'close', name: g.name, ok: false, error: errText(d, res.error) });
      const remaining: number[] = res.data?.remaining ?? [];
      const log: LogDraft = { kind: 'close', name: g.name, ok: remaining.length === 0, count: pids.length - remaining.length };
      if (remaining.length) {
        return {
          tone: 'warn',
          title: fill(d.fl.remaining, { n: remaining.length, procs: f.pl(d.pl.proc, remaining.length) }),
          sub: d.fl.remainingSub,
          next: killFlow(c, g, remaining, false),
          log,
        };
      }
      return { title: fill(d.fl.closedOk, { x: g.name }), log };
    },
  };
}

/* ---------- Startup ---------- */
export function startupFlow(c: FlowCtx, e: StartupEntry, group: StartupEntry[]): Flow {
  const { d } = c;
  const on = !e.enabled;
  // Toggle every entry of the same program that is in the opposite state
  const items = (group.length ? group : [e]).filter(x => x.enabled !== on);
  const admin = items.some(x => x.source === 'task' || x.hive === 'HKLM');
  return {
    key: c.uid(),
    title: fill(on ? d.cf.tOn : d.cf.tOff, { x: e.name }),
    confirmLabel: on ? d.cf.btnOn : d.cf.btnOff,
    admin,
    body: () => <StartupBody e={e} items={items} />,
    run: async (_form, line) => {
      const undo: { entry: StartupEntry; prev: boolean }[] = [];
      let error: string | undefined;
      for (const x of items) {
        const res = await api.runAction('startup', { source: x.source, hive: x.hive, target: x.target, sub: x.approved, enabled: on }, line);
        if (res.ok) undo.push({ entry: x, prev: typeof res.data?.prev === 'boolean' ? res.data.prev : !on });
        else error = errText(d, res.error);
      }
      c.reload('startup');
      const log: LogDraft = { kind: 'startup', name: e.name, on, ok: !error, count: undo.length, error, undo: undo.length ? { type: 'startup', items: undo } : undefined };
      if (!undo.length) return fail(d, error, log);
      if (error) return { tone: 'warn', title: d.cf.partial, sub: error, log };
      return { title: fill(on ? d.cf.doneOn : d.cf.doneOff, { x: e.name }), sub: d.fl.doneSub, log };
    },
  };
}

/* ---------- Services ---------- */
export function serviceFlow(c: FlowCtx, v: ServiceInfo): Flow {
  const { d } = c;
  const toManual = v.start === 'auto' || v.start === 'delayed';
  return {
    key: c.uid(),
    title: fill(toManual ? d.cf.tManual : d.cf.tAuto, { x: v.display }),
    confirmLabel: d.cf.applyAdmin,
    admin: true,
    body: () => <ServiceBody s={v} />,
    run: async (_form, line) => {
      const res = await api.runAction('service', { name: v.name, start: toManual ? 'manual' : 'auto' }, line);
      c.reload('services');
      const prev = String(res.data?.prev ?? v.start);
      const log: LogDraft = { kind: 'service', name: v.display, on: !toManual, ok: res.ok, error: res.ok ? undefined : errText(d, res.error), undo: res.ok ? { type: 'service', name: v.name, prev } : undefined };
      if (!res.ok) return fail(d, res.error, log);
      return { title: fill(toManual ? d.cf.doneManual : d.cf.doneAuto, { x: v.display }), sub: d.cf.stillRunning, log };
    },
  };
}

/* ---------- Undo from the activity log ---------- */
export function undoFlow(c: FlowCtx, entry: LogEntry): Flow | null {
  const { d } = c;
  const u = entry.undo;
  if (!u || entry.undone) return null;
  const title = logTitle(entry, d);
  const admin = u.type === 'service' || (u.type === 'leftovers' && u.machine) || (u.type === 'startup' && u.items.some(i => i.entry.source === 'task' || i.entry.hive === 'HKLM'));
  const note = u.type === 'startup' ? d.lg.undoStartup
    : u.type === 'service' ? fill(d.lg.undoService, { x: (d.st.start as Record<string, string>)[u.prev] ?? u.prev })
      : d.lg.undoLeftovers;
  return {
    key: c.uid(),
    title: fill(d.lg.undoTitle, { x: title }),
    confirmLabel: d.lg.undo,
    admin,
    body: () => <>
      <Facts rows={[[d.lg.hAction, title], [d.lg.hDate, c.f.stamp(entry.at)]]} />
      <Note>{note}</Note>
    </>,
    run: async (_form, line) => {
      let ok = true;
      let error: string | undefined;
      if (u.type === 'startup') {
        for (const it of u.items) {
          const res = await api.runAction('undo', { type: 'startup', entry: { ...it.entry, sub: it.entry.approved }, prev: it.prev }, line);
          if (!res.ok) { ok = false; error = errText(d, res.error); }
        }
        c.reload('startup');
      } else {
        const res = await api.runAction('undo', u, line);
        ok = res.ok;
        if (!res.ok) error = errText(d, res.error);
        if (u.type === 'service') c.reload('services');
        else { c.measureJunk(); c.refreshDrives(); c.reload('programs'); }
      }
      const log: LogDraft = { kind: 'undo', name: title, ok, error };
      if (!ok) return fail(d, error, log);
      api.logPatch(entry.id, { undone: true }).catch(() => { /* the in-memory log already reflects it */ });
      c.markUndone(entry.id);
      return { title: d.lg.undoDone, log };
    },
  };
}
