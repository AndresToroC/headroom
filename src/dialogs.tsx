// Action dialogs: preview → confirmation → live console → result (with activity log and undo).
import React, { useRef, useState } from 'react';
import { fill, useI18n } from './i18n';
import { useStore } from './store';
import * as api from './api';
import { Btn, Check, Console, Dialog, Facts, Icon, Impact, Note, Pill, Result, RiskPill, Spinner, cx, sum } from './ui';
import { RECIPES, isWsl, programKb } from './kb';
import type { Dict } from './locales/es';
import type { ConsoleLine, Junk, JunkDetail, Leftover, LeftoverConf, LogEntry, ProcGroup, ProgramInfo, RecipeInfo, ServiceInfo, StartupEntry } from './types';

/* eslint-disable @typescript-eslint/no-explicit-any */
export type Form = Record<string, any>;
export type LogDraft = Omit<LogEntry, 'id' | 'at'>;
export interface Outcome { tone?: 'warn' | 'bad'; title: string; sub?: string; next?: Flow; log?: LogDraft }
export interface Flow {
  key: number;
  title: string;
  confirmLabel: string;
  /** Requires the helper service */
  admin: boolean;
  init?: Form;
  body: (form: Form, set: (p: Form) => void) => React.ReactNode;
  /** Checkboxes that must be ticked before running */
  acks?: string[];
  ready?: (form: Form) => boolean;
  run: (form: Form, line: (l: ConsoleLine) => void) => Promise<Outcome>;
}

/** Readable message for a core error ("helper-missing", "locked", "restore-point: …") */
export function errText(d: Dict, e: unknown): string {
  const s = String(e ?? '').trim();
  const code = s.split(':')[0].trim();
  const map = d.err as Record<string, string>;
  return map[s] ?? map[code] ?? fill(d.err.generic, { x: s });
}

/* ---------- Notice when the helper service is missing ---------- */
export function HelperNote({ text }: { text?: string }) {
  const { d } = useI18n();
  const s = useStore();
  const h = s.helper;
  return (
    <Note tone="warn">
      <div className="stack">
        <span>{text ?? d.fl.needHelper}{h && !h.perMachine ? ' ' + d.fl.needPerMachine : ''}</span>
        {h?.perMachine && !h.running && <div><Btn icon="shield" onClick={s.installHelper}>{d.fl.installHelper}</Btn></div>}
      </div>
    </Note>
  );
}

/* ---------- Generic action dialog ---------- */
export function FlowDialog({ flow, onClose, onNext }: { flow: Flow; onClose: () => void; onNext: (f: Flow) => void }) {
  const { d } = useI18n();
  const s = useStore();
  const [form, setForm] = useState<Form>(flow.init ?? {});
  const [acks, setAcks] = useState<boolean[]>(() => (flow.acks ?? []).map(() => false));
  const [phase, setPhase] = useState<'preview' | 'running' | 'done'>('preview');
  const [lines, setLines] = useState<ConsoleLine[]>([]);
  const [out, setOut] = useState<Outcome | null>(null);
  const blocked = flow.admin && !s.helper?.running;
  const canRun = !blocked && acks.every(Boolean) && (flow.ready ? flow.ready(form) : true);
  const busy = phase === 'running';

  const start = async () => {
    setPhase('running');
    const buf: ConsoleLine[] = [];
    const line = (l: ConsoleLine) => { buf.push(l); setLines(x => [...x, l]); };
    let o: Outcome;
    try {
      o = await flow.run(form, line);
    } catch (e) {
      o = { tone: 'bad', title: d.fl.failed, sub: errText(d, e) };
    }
    if (o.log) s.addLog({ ...o.log, lines: buf.slice(-40) });
    setOut(o);
    setPhase('done');
  };

  const footer = phase === 'preview'
    ? <>
      {flow.admin && <span className="grow"><Pill icon="shield">{d.c.admin}</Pill></span>}
      <Btn onClick={onClose}>{d.c.cancel}</Btn>
      <Btn variant="accent" icon={flow.admin ? 'shield' : 'play'} disabled={!canRun} onClick={start}>{flow.confirmLabel}</Btn>
    </>
    : phase === 'running'
      ? <><span className="grow row nowrap cap"><Spinner />{d.c.running}</span><Btn disabled>{d.c.close}</Btn></>
      : <>
        {out?.next && <Btn variant="accent" icon={out.next.admin ? 'shield' : 'play'} onClick={() => onNext(out.next!)}>{out.next.confirmLabel}</Btn>}
        <Btn variant={out?.next ? 'standard' : 'accent'} onClick={onClose}>{d.c.close}</Btn>
      </>;

  return (
    <Dialog title={flow.title} onClose={busy ? undefined : onClose} busy={busy} width={680} footer={footer}>
      {phase === 'preview' && <>
        {flow.body(form, p => setForm(f => ({ ...f, ...p })))}
        {blocked && <HelperNote />}
        {acks.length > 0 && (
          <div className="acks">
            {flow.acks!.map((a, i) => <Check key={i} checked={acks[i]} onChange={v => setAcks(x => x.map((y, j) => (j === i ? v : y)))}>{a}</Check>)}
          </div>
        )}
      </>}
      {phase !== 'preview' && <>
        {out && <Result title={out.title} sub={out.sub} tone={out.tone} />}
        <Console lines={lines} busy={busy} />
      </>}
    </Dialog>
  );
}

/* ---------- Recipe cleanup ---------- */
function stepText(st: RecipeInfo['steps'][number]): string {
  if (st.line) return st.line;
  if (st.op === 'delete_old') return 'delete_old ' + (st.path ?? '') + ' · ' + (st.days ?? 7) + ' d';
  if (st.paths.length) return st.op + ' ' + st.paths.join(', ');
  return st.op + (st.suffix ? ' ' + st.suffix : '');
}

export function RecipeBody({ j, recipe }: { j: Junk; recipe?: RecipeInfo }) {
  const { d, f } = useI18n();
  const meta = RECIPES[j.id];
  const t = d.rec[j.id];
  const old = j.details.find(x => x.label === 'old');
  const swap = j.details.find(x => x.label === 'swap');
  const vars = {
    x: f.size(j.size), n: j.id === 'temp' ? f.num(old?.count ?? 0) : f.num(j.count),
    old: f.size(old?.size ?? 0), swap: f.size(swap?.size ?? 0), swapN: swap?.count ?? 0,
  };
  const label = j.reclaim === 0 ? d.fl.unknownLbl : j.reclaim < j.size ? fill(d.fl.partLbl, { x: f.size(j.size) }) : d.fl.fullLbl;
  const details = j.id === 'nodemods' ? [] : j.details.filter(x => x.label !== 'old' && x.label !== 'swap');
  const admin = recipe ? recipe.steps.some(x => x.admin) : meta.admin;
  return <>
    {j.size > 0 && <Impact bytes={j.reclaim || j.size} label={label} />}
    <Facts rows={[
      [d.fl.what, <code className="code">{t.cmd}</code>],
      j.paths.length > 0 && j.id !== 'nodemods' && [d.fl.where, <div className="stack" style={{ gap: 2 }}>{j.paths.slice(0, 6).map(p => <span key={p} className="mono">{p}</span>)}</div>],
      details.length > 0 && [d.fl.found, <div className="stack" style={{ gap: 2 }}>{details.slice(0, 8).map(x => <span key={x.label}><span className="mono">{x.label}</span> · {f.size(x.size)}</span>)}</div>],
      recipe && recipe.steps.length > 1 && [d.fl.steps, <ol className="rules">{recipe.steps.map((st, i) => <li key={i}><code className="code">{stepText(st)}</code>{st.admin && <> <Pill icon="shield">{d.c.admin}</Pill></>}</li>)}</ol>],
      [d.fl.perms, admin ? <span className="row nowrap"><Icon name="shield" size={14} />{d.fl.helperPerm}</span> : d.fl.userPerm],
      [d.fl.riskLbl, <RiskPill risk={meta.risk} />],
      !!t.rules && [d.fl.rules, <ul className="rules">{t.rules.map((x, i) => <li key={i}>{fill(x, vars)}</li>)}</ul>],
    ]} />
    <Note>{fill(t.why, vars)}</Note>
  </>;
}

/** Checkbox list for picking folders (forgotten node_modules) */
export function PathPicker({ items, sel, onChange }: { items: JunkDetail[]; sel: string[]; onChange: (v: string[]) => void }) {
  const { d, f } = useI18n();
  const set = new Set(sel);
  const toggle = (p: string, v: boolean) => { const n = new Set(set); if (v) n.add(p); else n.delete(p); onChange([...n]); };
  return (
    <div className="stack" style={{ gap: 8 }}>
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <strong>{d.fl.nmPick}</strong>
        <span className="row nowrap">
          <span className="cap tabnum">{f.size(sum(items.filter(x => set.has(x.label)), x => x.size))}</span>
          <Btn className="sm" onClick={() => onChange(items.map(x => x.label))}>{d.fl.nmAll}</Btn>
          <Btn className="sm" onClick={() => onChange([])}>{d.fl.nmNone}</Btn>
        </span>
      </div>
      <div className="lo-list">
        {items.map(x => (
          <label className="lo-row" key={x.label}>
            <input type="checkbox" checked={set.has(x.label)} onChange={e => toggle(x.label, e.target.checked)} />
            <span className="tgt">{x.label}</span>
            <span className="size">{f.size(x.size)}</span>
          </label>
        ))}
      </div>
    </div>
  );
}

/** Custom recipe from %ProgramData%\Headroom\recipes */
export function CustomRecipeBody({ r }: { r: RecipeInfo }) {
  const { d } = useI18n();
  return <>
    <Note tone="warn">{d.fl.customNote}</Note>
    <Facts rows={[
      [d.fl.steps, <ol className="rules">{r.steps.map((st, i) => <li key={i}><code className="code">{stepText(st)}</code>{st.admin && <> <Pill icon="shield">{d.c.admin}</Pill></>}</li>)}</ol>],
      [d.fl.riskLbl, <RiskPill risk={r.risk} />],
    ]} />
  </>;
}

/* ---------- Close app ---------- */
export function CloseBody({ g, pids, force }: { g: ProcGroup; pids?: number[]; force?: boolean }) {
  const { d } = useI18n();
  const { snap } = useStore();
  const mine = snap ? g.session === snap.session : true;
  return <>
    {!pids && <Impact bytes={g.private} label={d.fl.ramLbl} />}
    <Facts rows={[
      [d.fl.procs, (pids ? pids.length : g.procs) + ' · ' + g.exe],
      g.company && [d.fl.company, g.company],
      g.path && [d.fl.exe, <span className="mono">{g.path}</span>],
      [d.fl.how, force ? d.fl.forceHow : isWsl(g) ? d.fl.wslHow : d.fl.defaultHow],
      [d.fl.user, fill(d.fl.userSess, { user: g.user || d.c.system, n: g.session })],
      !mine && [d.fl.perms, d.fl.otherSess],
    ]} />
  </>;
}

/* ---------- Startup ---------- */
export function StartupBody({ e, items }: { e: StartupEntry; items: StartupEntry[] }) {
  const { d } = useI18n();
  const off = e.enabled;
  const hive = e.scope === 'user' ? 'HKCU' : 'HKLM';
  return <>
    <Facts rows={[
      [d.cf.origin, <><div>{fill(d.st.src[e.source], { hive })}</div><div className="mono cap">{e.location}</div></>],
      e.command && [d.cf.command, <code className="code">{e.command}</code>],
      [d.cf.appliesTo, d.st.scope[e.scope]],
      [d.cf.what, off ? d.st.how[e.source] : d.cf.reenable],
      items.length > 1 && [d.cf.entries, <div className="stack" style={{ gap: 2 }}>{items.map(x => <span key={x.id} className="mono cap">{x.target}</span>)}</div>],
      [d.cf.effect, fill(off ? d.cf.effOff : d.cf.effOn, { x: e.name })],
      [d.cf.reversible, d.cf.yes],
    ]} />
  </>;
}

/* ---------- Services ---------- */
export function ServiceBody({ s }: { s: ServiceInfo }) {
  const { d } = useI18n();
  const toManual = s.start === 'auto' || s.start === 'delayed';
  const cmd = 'sc config "' + s.name + '" start= ' + (toManual ? 'demand' : 'auto');
  return <>
    <Facts rows={[
      [d.cf.service, <><div>{s.display}</div><div className="mono cap">{s.name}{s.company ? ' · ' + s.company : ''}</div></>],
      s.description && [d.cf.description, s.description],
      [d.cf.startType, d.st.start[s.start] + ' → ' + (toManual ? d.st.start.manual : d.st.start.auto)],
      [d.cf.command, <code className="code">{cmd}</code>],
      [d.cf.perms, d.cf.closedList],
      [d.cf.reversible, d.cf.yes],
    ]} />
    <p className="cap" style={{ margin: 0 }}>{d.cf.stillRunning}</p>
  </>;
}

/* ---------- Uninstall: preview ---------- */
export function UninstallBody({ p }: { p: ProgramInfo }) {
  const { d } = useI18n();
  const kb = programKb(p);
  return <>
    <Impact bytes={p.size} label={p.size == null ? d.un.impactUnknown : d.un.impact} />
    <Facts rows={[
      [d.un.program, p.name + (p.version ? ' ' + p.version : '') + (p.publisher ? ' · ' + p.publisher : '')],
      [d.un.method, <code className="code">{p.method || '—'}</code>],
      p.location && [d.un.location, <span className="mono">{p.location}</span>],
      [d.un.before, d.un.restorePoint],
      [d.un.after, d.un.afterText],
      [d.un.perms, <span className="row nowrap"><Icon name="shield" size={14} />{d.un.permsText}</span>],
    ]} />
    {kb.shared && <Note tone="warn"><strong>{d.un.sharedTitle}</strong> {d.pg.kbShared}</Note>}
    <p className="cap" style={{ margin: 0 }}>{d.un.waitNote}</p>
  </>;
}

/* ---------- Full uninstall: uninstaller → leftovers → review → removal ---------- */
type UStage = 'preview' | 'running' | 'after' | 'searching' | 'review' | 'removing' | 'done';
const CONF_ORDER: LeftoverConf[] = ['seguro', 'revisar', 'compartido'];

export function UninstallDialog({ p, onClose }: { p: ProgramInfo; onClose: () => void }) {
  const { d, f } = useI18n();
  const s = useStore();
  const kb = programKb(p);
  const [stage, setStage] = useState<UStage>('preview');
  const [lines, setLines] = useState<ConsoleLine[]>([]);
  const [removed, setRemoved] = useState<{ ok: boolean; error?: string } | null>(null);
  const [items, setItems] = useState<Leftover[]>([]);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [ackPerm, setAckPerm] = useState(false);
  const [ackNoRestore, setAckNoRestore] = useState(false);
  const [result, setResult] = useState<{ tone?: 'warn' | 'bad'; title: string; sub?: string; retry?: boolean } | null>(null);
  const buf = useRef<ConsoleLine[]>([]);
  const helperOk = !!s.helper?.running;
  const prog = { id: p.id, name: p.name, publisher: p.publisher, method: p.method, location: p.location, source: p.source };
  const line = (l: ConsoleLine) => { buf.current.push(l); setLines(x => [...x, l]); };
  const selectable = (x: Leftover) => x.conf !== 'compartido' && (x.scope === 'user' || helperOk);

  const search = async () => {
    setStage('searching');
    let list: Leftover[] = [];
    try { list = await api.leftoversFind(p); } catch { /* no readable leftovers */ }
    // Shared components: nothing is marked as safe
    const adj = list.map(x => (kb.shared && x.conf === 'seguro' ? { ...x, conf: 'revisar' as const } : x));
    setItems(adj);
    setSel(new Set(adj.filter(x => x.conf === 'seguro' && selectable(x) && x.extra !== 'permanent').map(x => x.id)));
    setStage('review');
  };

  const uninstall = async () => {
    setStage('running');
    buf.current = [];
    let ok = false, error: string | undefined;
    try {
      const res = await api.runAction('uninstall', { program: prog }, line);
      ok = res.ok && !!res.data?.removed;
      if (!res.ok) error = errText(d, res.error);
    } catch (e) { error = errText(d, e); }
    s.addLog({ kind: 'uninstall', name: p.name, ok, error, lines: buf.current.slice(-40) });
    s.reload('programs');
    setRemoved({ ok, error });
    if (ok) await search(); else setStage('after');
  };

  const chosen = items.filter(x => sel.has(x.id));
  const permanent = chosen.filter(x => x.extra === 'permanent' || x.kind === 'wsl');
  const anyMachine = chosen.some(x => x.scope === 'machine');

  const remove = async () => {
    setStage('removing');
    setLines([]);
    buf.current = [];
    const batch = 'hr-' + Date.now();
    const size = sum(chosen, x => x.size);
    try {
      const res = await api.runAction('leftovers', { program: prog, items: chosen, batch, allowNoRestore: ackNoRestore }, line);
      s.addLog({
        kind: 'leftovers', name: p.name, ok: res.ok, count: chosen.length, size, error: res.ok ? undefined : errText(d, res.error),
        lines: buf.current.slice(-40), undo: res.ok ? { type: 'leftovers', batch, machine: !!res.data?.machine } : undefined,
      });
      setResult(res.ok
        ? { title: fill(d.un.doneLeft, { n: chosen.length, x: p.name }), sub: d.un.doneLeftSub }
        : { tone: 'bad', title: d.fl.failed, sub: errText(d, res.error), retry: true });
    } catch (e) {
      setResult({ tone: 'bad', title: d.fl.failed, sub: errText(d, e), retry: true });
    }
    s.measureJunk();
    s.refreshDrives();
    setStage('done');
  };

  const stepIdx = stage === 'preview' || stage === 'running' || stage === 'after' ? 0 : stage === 'searching' ? 1 : stage === 'review' ? 2 : 3;
  const steps = [d.un.s1, d.un.s2, d.un.s3, d.un.s4];
  const busy = stage === 'running' || stage === 'searching' || stage === 'removing';

  let footer: React.ReactNode;
  if (stage === 'preview') footer = <><Btn onClick={onClose}>{d.c.cancel}</Btn><Btn variant="accent" icon="play" onClick={uninstall}>{d.un.run}</Btn></>;
  else if (busy) footer = <><span className="grow row nowrap cap"><Spinner />{d.c.running}</span><Btn disabled>{d.c.close}</Btn></>;
  else if (stage === 'after') footer = <><Btn onClick={onClose}>{d.c.close}</Btn><Btn variant="accent" icon="search" onClick={search}>{d.un.findAnyway}</Btn></>;
  else if (stage === 'review') footer = <>
    <Btn onClick={onClose}>{items.length ? d.un.skip : d.c.close}</Btn>
    {items.length > 0 && <Btn variant="accent" icon={anyMachine ? 'shield' : 'trash'} disabled={!chosen.length || (permanent.length > 0 && !ackPerm)} onClick={remove}>{fill(d.un.removeBtn, { n: chosen.length })}</Btn>}
  </>;
  else footer = <>{result?.retry && <Btn onClick={() => { setResult(null); setStage('review'); }}>{d.c.back}</Btn>}<Btn variant="accent" onClick={onClose}>{d.c.close}</Btn></>;

  return (
    <Dialog title={fill(d.un.tPreview, { x: p.name })} onClose={busy ? undefined : onClose} busy={busy} width={720} footer={footer}>
      <div className="stepper">
        {steps.map((t, i) => <React.Fragment key={i}>{i > 0 && <Icon name="chevron" size={12} />}<span className={cx(i === stepIdx && 'on')}>{t}</span></React.Fragment>)}
      </div>

      {stage === 'preview' && <UninstallBody p={p} />}

      {(stage === 'running' || stage === 'after') && <>
        {stage === 'after' && removed && (removed.error
          ? <Result tone="bad" title={d.fl.failed} sub={removed.error} />
          : <Result tone="warn" title={d.un.stillThere} sub={d.un.stillThereSub} />)}
        <Console lines={lines} busy={stage === 'running'} />
      </>}

      {stage === 'searching' && <>
        {removed?.ok && <Result title={fill(d.un.removedOk, { x: p.name })} />}
        <div className="row nowrap cap"><Spinner />{d.un.searching}</div>
      </>}

      {stage === 'review' && <>
        {removed?.ok && <Result title={fill(d.un.removedOk, { x: p.name })} />}
        {items.length === 0
          ? <Note>{d.un.noLeftovers}. {d.un.noLeftoversSub}</Note>
          : <>
            {kb.shared && <Note tone="warn">{d.un.sharedNote}</Note>}
            <div className="lo-sum">
              <strong>{fill(d.un.selected, { n: chosen.length, x: f.size(sum(chosen, x => x.size)) })}</strong>
            </div>
            <div className="lo-list">
              {CONF_ORDER.map(conf => {
                const group = items.filter(x => x.conf === conf);
                if (!group.length) return null;
                return (
                  <React.Fragment key={conf}>
                    <div className="lo-group"><Pill tone={conf === 'seguro' ? 'ok' : 'warn'}>{d.un.conf[conf]}</Pill>{d.un.confSub[conf]}</div>
                    {group.map(x => (
                      <label className="lo-row" key={x.id}>
                        <input type="checkbox" checked={sel.has(x.id)} disabled={!selectable(x)}
                          onChange={e => setSel(o => { const n = new Set(o); if (e.target.checked) n.add(x.id); else n.delete(x.id); return n; })} />
                        <span className="min0">
                          <span className="row nowrap" style={{ gap: 6 }}>
                            <Pill>{d.un.kind[x.kind]}</Pill>
                            <span className="cap">{d.un.why[x.why]} · {d.un.scope[x.scope]}</span>
                            {x.scope === 'machine' && <Icon name="shield" size={12} />}
                          </span>
                          <span className="tgt" style={{ display: 'block' }}>{x.target}{x.extra && x.extra !== 'permanent' && x.kind !== 'run' ? ' · ' + x.extra : ''}</span>
                        </span>
                        <span className="size">{x.size != null ? f.size(x.size) : ''}</span>
                      </label>
                    ))}
                  </React.Fragment>
                );
              })}
            </div>
            <div className="stack" style={{ gap: 6 }}>
              <span className="cap">{d.un.howUser}</span>
              <span className="cap">{d.un.howMachine}</span>
            </div>
            {!helperOk && items.some(x => x.scope === 'machine' && x.conf !== 'compartido') && <HelperNote text={d.un.needHelperMachine} />}
            {(permanent.length > 0 || anyMachine) && (
              <div className="acks">
                {permanent.length > 0 && <Check checked={ackPerm} onChange={setAckPerm}>{fill(d.un.ackPermanent, { n: permanent.length })}</Check>}
                {anyMachine && <Check checked={ackNoRestore} onChange={setAckNoRestore}>{d.un.ackNoRestore}</Check>}
              </div>
            )}
          </>}
      </>}

      {(stage === 'removing' || stage === 'done') && <>
        {result && <Result title={result.title} sub={result.sub} tone={result.tone} />}
        <Console lines={lines} busy={stage === 'removing'} />
      </>}
    </Dialog>
  );
}

/* ---------- "What is this?": local knowledge base and optional AI explanation ---------- */
export interface ExplainItem { kind: 'process' | 'program' | 'service' | 'startup'; name: string; exe?: string; path?: string; company?: string; extra?: string; local?: string }

/** Strips the user name from paths before sending them */
const anon = (x?: string) => (x ?? '').replace(/\\users\\[^\\]+/gi, '\\Users\\%USERNAME%');

export function ExplainDialog({ item, onClose }: { item: ExplainItem; onClose: () => void }) {
  const { d, lang } = useI18n();
  const s = useStore();
  const [state, setState] = useState<{ busy: boolean; text?: string; error?: string }>({ busy: false });
  const payload: api.AiItem = { kind: item.kind, name: item.name, exe: item.exe ?? '', path: anon(item.path), company: item.company ?? '', extra: anon(item.extra) };
  const preview = 'Kind: ' + payload.kind + '\nName: ' + payload.name + '\nExecutable: ' + payload.exe + '\nPath: ' + payload.path + '\nPublisher: ' + payload.company + '\nOther details: ' + payload.extra;
  const ask = () => {
    setState({ busy: true });
    api.aiExplain(payload, lang).then(
      text => setState({ busy: false, text }),
      e => {
        const code = String(e);
        setState({ busy: false, error: (d.ex.err as Record<string, string>)[code] ?? fill(d.err.generic, { x: code }) });
      },
    );
  };
  return (
    <Dialog title={fill(d.ex.title, { x: item.name })} onClose={state.busy ? undefined : onClose} busy={state.busy} width={640}
      footer={<>
        {s.aiOn && !state.text && <Btn variant="accent" icon="globe" disabled={state.busy} onClick={ask}>{state.busy ? <><Spinner />{d.ex.asking}</> : d.ex.ask}</Btn>}
        <Btn variant={s.aiOn && !state.text ? 'standard' : 'accent'} onClick={onClose}>{d.c.close}</Btn>
      </>}>
      <Facts rows={[
        [d.ex.kinds[item.kind], <><div>{item.name}</div>{item.company && <div className="cap">{item.company}</div>}</>],
        item.path && ['', <span className="mono cap">{item.path}</span>],
      ]} />
      <div className="stack" style={{ gap: 6 }}>
        <strong>{d.ex.local}</strong>
        <p className="explain" style={{ margin: 0 }}>{item.local || d.ex.unknown}</p>
      </div>
      {state.text && (
        <div className="stack" style={{ gap: 6 }}>
          <strong>{d.ex.aiAnswer}</strong>
          <p className="explain" style={{ margin: 0 }}>{state.text}</p>
          <span className="cap">{d.ex.aiNote}</span>
        </div>
      )}
      {state.error && <Note tone="warn">{state.error}</Note>}
      {!state.text && (s.aiOn
        ? <div className="stack" style={{ gap: 6 }}><span className="cap">{d.ex.willSend}</span><div className="sendbox">{preview}</div></div>
        : <Note><div className="stack"><span>{d.ex.noKey}</span><div><Btn className="sm" onClick={() => { onClose(); s.go('config'); }}>{d.ex.goSettings}</Btn></div></div></Note>)}
    </Dialog>
  );
}
