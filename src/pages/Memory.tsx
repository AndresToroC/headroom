import React, { useState } from 'react';
import { fill, useI18n } from '../i18n';
import { useStore } from '../store';
import { Btn, Icon, Pill, Spinner, Stat, Toggle, cx, initials, sum } from '../ui';
import { isWsl, procKb, procLock } from '../kb';
import type { ProcGroup } from '../types';

type SortKey = 'name' | 'procs' | 'priv' | 'ws';
const KIDS_SHOWN = 8;

export function MemoryPage() {
  const { d, f } = useI18n();
  const s = useStore();
  const [q, setQ] = useState('');
  const [sort, setSort] = useState<{ key: SortKey; dir: number }>({ key: 'priv', dir: -1 });
  const [open, setOpen] = useState<Record<string, boolean>>({});
  const snap = s.snap;
  if (!snap) return <div className="page"><h1>{d.mem.title}</h1><div className="row cap"><Spinner />{d.c.loading}</div></div>;

  const own = snap.session;
  const sessions = [...new Set(snap.groups.map(g => g.session))].sort((a, b) => a - b);
  const others = sessions.filter(x => x !== own && x !== 0);
  const visible = snap.groups.filter(g => s.allSessions || g.session === own || g.session === 0);
  const rows = visible
    .filter(g => !q || (g.name + ' ' + g.exe + ' ' + g.company).toLowerCase().includes(q.toLowerCase()))
    .sort((a, b) => {
      const k = sort.key;
      const va = k === 'name' ? a.name.toLowerCase() : k === 'procs' ? a.procs : k === 'priv' ? a.private : a.ws;
      const vb = k === 'name' ? b.name.toLowerCase() : k === 'procs' ? b.procs : k === 'priv' ? b.private : b.ws;
      return (va > vb ? 1 : va < vb ? -1 : 0) * sort.dir;
    });
  const maxPriv = Math.max(1, ...rows.map(r => r.private));
  const used = snap.total - snap.available;
  const H = (key: SortKey, label: string, cls?: string, tip?: string) => (
    <div className={cls} title={tip}>
      <button type="button" onClick={() => setSort(o => ({ key, dir: o.key === key ? -o.dir : key === 'name' ? 1 : -1 }))}>
        {label}{sort.key === key && <Icon name={sort.dir < 0 ? 'chevronDown' : 'chevronUp'} size={12} />}
      </button>
    </div>
  );
  const userOf = (g: ProcGroup) => g.user || (g.kids[0] && s.users[String(g.kids[0].pid)]) || (g.session === 0 ? d.c.system : d.c.noAccess);
  const explain = (g: ProcGroup) => {
    const note = procKb(g);
    const lock = procLock(g);
    s.explain({ kind: 'process', name: g.name, exe: g.exe, path: g.path, company: g.company, extra: g.procs + ' processes', local: note ? d.ex.proc[note] : lock ? d.mem.lock[lock] : undefined });
  };

  return (
    <div className="page">
      <div className="page-head">
        <div className="left">
          <h1>{d.mem.title}</h1>
          <span className="live">{s.hidden ? <><i className="paused" />{d.mem.paused}</> : <><i />{d.mem.live}</>}</span>
        </div>
        <div className="row">
          <div className="search">
            <Icon name="search" size={14} />
            <input id="mem-q" type="search" placeholder={d.mem.searchPh} value={q} onChange={e => setQ(e.target.value)} aria-label={d.mem.searchPh} />
          </div>
          <label className="toggle-label" htmlFor="all-sessions" title={others.length ? undefined : d.mem.noOthers}>
            <Toggle id="all-sessions" on={s.allSessions} disabled={!others.length} onClick={() => s.setAllSessions(!s.allSessions)} />
            {d.mem.allSessions}<Pill icon="shield">{d.c.admin}</Pill>
          </label>
        </div>
      </div>
      <div className="card stats">
        <Stat label={d.mem.inUse} value={f.size(used)} sub={fill(d.mem.ofTotal, { pct: f.pct(used / snap.total * 100), total: f.size(snap.total) })} />
        <Stat label={d.mem.free} value={f.size(snap.available)} sub={d.mem.availNow} />
        <Stat label={d.mem.apps} value={visible.length} sub={fill(d.mem.processes, { n: f.num(sum(visible, g => g.procs)) })} />
        <Stat label={d.mem.sessions} value={sessions.length} sub={s.allSessions ? fill(d.mem.sessAll, { list: sessions.join(', ') }) : others.length ? fill(d.mem.sessOwn, { n: own }) : d.mem.noOthers} />
      </div>
      <section className="card">
        <div className="tbl-wrap">
          <div className="tbl mem" role="table" aria-label={d.mem.tableAria}>
            <div className="tr th" role="row">
              <div />
              {H('name', d.mem.hApp)}
              {H('procs', d.mem.hProcs, 'num')}
              {H('priv', d.mem.hPriv, undefined, d.mem.hPrivTip)}
              {H('ws', d.mem.hWs, 'num', d.mem.hWsTip)}
              <div>{d.mem.hUser}</div>
              <div />
            </div>
            {rows.map(g => {
              const lock = procLock(g);
              const kids = g.kids.slice(0, KIDS_SHOWN);
              const rest = g.kids.slice(KIDS_SHOWN);
              return (
                <React.Fragment key={g.id}>
                  <div className={cx('tr', g.session !== own && g.session !== 0 && 'other')} role="row">
                    <button type="button" className="chev" aria-expanded={!!open[g.id]} aria-label={fill(open[g.id] ? d.mem.collapse : d.mem.expand, { x: g.name })}
                      onClick={() => setOpen(o => ({ ...o, [g.id]: !o[g.id] }))}>
                      <Icon name={open[g.id] ? 'chevronDown' : 'chevron'} size={14} />
                    </button>
                    <div className="app-cell">
                      <div className="app-ico">{initials(g.name)}</div>
                      <div className="min0">
                        <div className="app-name"><span>{g.name}</span>{lock && <Pill icon="lock">{d.c.protected}</Pill>}<button type="button" className="info-btn" title={d.ex.what} aria-label={d.ex.what + ' ' + g.name} onClick={() => explain(g)}><Icon name="info" size={14} /></button></div>
                        <div className="app-desc" title={g.path || g.exe}>{g.company ? g.company + ' · ' : ''}{g.exe}</div>
                      </div>
                    </div>
                    <div className="num">{g.procs}</div>
                    <div className="wsbar"><div className="meter thin"><i className="used" style={{ width: g.private / maxPriv * 100 + '%' }} /></div><span className="num">{f.size(g.private)}</span></div>
                    <div className="num cap">{f.size(g.ws)}</div>
                    <div className="userc"><Icon name="user" size={14} />{userOf(g)} · {g.session}</div>
                    <div className="act">
                      {lock
                        ? <button type="button" className="locked" title={d.mem.lock[lock]} onClick={() => s.lockedInfo(g.name, d.mem.lock[lock])}><Icon name="lock" size={14} />{d.c.locked}</button>
                        : <Btn className="sm" icon={g.session !== own ? 'shield' : null} onClick={() => s.previewClose(g)}>{isWsl(g) ? d.mem.shutdownWsl : d.c.close}</Btn>}
                    </div>
                  </div>
                  {open[g.id] && kids.map(k => (
                    <div className="tr child" role="row" key={k.pid}>
                      <div />
                      <div className="child-cell">
                        <span className="mono">{g.exe}</span><span className="cap tabnum">PID {k.pid}</span>
                        {k.services.length > 0 && <span className="cap ellip" title={k.services.join(', ')}>{fill(d.mem.services, { list: k.services.join(', ') })}</span>}
                      </div>
                      <div className="num cap">1</div>
                      <div className="wsbar"><span style={{ flex: 1 }} /><span className="num">{f.size(k.private)}</span></div>
                      <div className="num cap">{f.size(k.ws)}</div>
                      <div />
                      <div />
                    </div>
                  ))}
                  {open[g.id] && rest.length > 0 && (
                    <div className="tr child" role="row">
                      <div />
                      <div className="child-cell cap">{fill(d.mem.more, { n: rest.length, procs: f.pl(d.pl.proc, rest.length) })}</div>
                      <div className="num cap">{rest.length}</div>
                      <div className="wsbar"><span style={{ flex: 1 }} /><span className="num cap">{f.size(sum(rest, k => k.private))}</span></div>
                      <div className="num cap">{f.size(sum(rest, k => k.ws))}</div>
                      <div />
                      <div />
                    </div>
                  )}
                </React.Fragment>
              );
            })}
          </div>
        </div>
        <div className="tbl-foot cap">{d.mem.foot}</div>
      </section>
    </div>
  );
}
