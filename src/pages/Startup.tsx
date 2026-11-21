import { useEffect, useMemo, useState } from 'react';
import { fill, useI18n } from '../i18n';
import { useStore } from '../store';
import { Icon, Note, Pill, Spinner, Stat, Toggle, cx, initials } from '../ui';
import { serviceKb, startupKb } from '../kb';
import type { StartupEntry } from '../types';

export function StartupPage() {
  const { d } = useI18n();
  const s = useStore();
  const [tab, setTab] = useState<'inicio' | 'servicios'>('inicio');
  useEffect(() => { s.ensure('startup'); s.ensure('services'); }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Group repeated entries of the same program (e.g. several startup tasks from one app)
  const entries = useMemo(() => {
    const map = new Map<string, StartupEntry & { count: number; enabledCount: number; members: StartupEntry[] }>();
    for (const e of s.startup.data ?? []) {
      const key = e.source + '|' + e.name.toLowerCase();
      const prev = map.get(key);
      if (prev) { prev.count++; prev.members.push(e); if (e.enabled) prev.enabledCount++; prev.enabled = prev.enabled || e.enabled; }
      else map.set(key, { ...e, count: 1, enabledCount: e.enabled ? 1 : 0, members: [e] });
    }
    return [...map.values()].sort((a, b) => Number(b.enabled) - Number(a.enabled) || a.name.localeCompare(b.name));
  }, [s.startup.data]);
  const services = s.services.data ?? [];
  const active = (s.startup.data ?? []).filter(x => x.enabled).length;
  const total = (s.startup.data ?? []).length;
  const auto = services.filter(x => x.start === 'auto' || x.start === 'delayed').length;
  const prot = entries.filter(x => startupKb(x).locked).length + services.filter(x => serviceKb(x).locked).length;

  return (
    <div className="page">
      <div className="page-head"><div className="left"><h1>{d.st.title}</h1><span className="sub">{d.st.sub}</span></div></div>
      <div className="card stats">
        <Stat label={d.st.bootCount} value={s.startup.data ? fill(d.st.ofEntries, { a: active, b: total }) : '…'} sub={d.st.activeEntries} />
        <Stat label={d.st.thirdParty} value={s.services.data ? fill(d.st.autoCount, { n: auto }) : '…'} sub={fill(d.st.detected, { n: services.length })} />
        <Stat label={d.st.protectedLbl} value={prot} sub={d.st.protectedSub} />
      </div>
      <div className="tabs" role="tablist">
        <button type="button" role="tab" className="tab" aria-selected={tab === 'inicio'} onClick={() => setTab('inicio')}>{d.st.tabStartup} <span className="cap">{total || ''}</span></button>
        <button type="button" role="tab" className="tab" aria-selected={tab === 'servicios'} onClick={() => setTab('servicios')}>{d.st.tabServices} <span className="cap">{services.length || ''}</span></button>
      </div>
      {tab === 'inicio' && (
        <div className="setlist">
          {!s.startup.data && <div className="row cap"><Spinner />{d.c.loading}</div>}
          {s.startup.error && <Note tone="warn">{fill(d.c.error, { x: s.startup.error })}</Note>}
          {s.startup.data && entries.length === 0 && <div className="cap">{d.st.empty}</div>}
          {entries.map(e => {
            const kb = startupKb(e);
            const msg = kb.locked ? d.st.kb[kb.locked] : kb.warn ? d.st.kb[kb.warn] : kb.note ? d.st.kb[kb.note] : '';
            const hive = e.scope === 'user' ? 'HKCU' : 'HKLM';
            return (
              <div className={cx('setrow svc', !e.enabled && 'off')} key={e.id}>
                <div className="app-ico">{initials(e.name)}</div>
                <div className="min0">
                  <div className="row nowrap">
                    <span className="strong ellip">{e.name}</span>
                    <button type="button" className="info-btn" title={d.ex.what} aria-label={d.ex.what + ' ' + e.name} onClick={() => s.explain({ kind: 'startup', name: e.name, exe: e.path.split('\\').pop(), path: e.path, company: e.publisher, extra: e.command, local: msg || undefined })}><Icon name="info" size={14} /></button>
                    {e.count > 1 && <Pill>×{e.count}</Pill>}
                    {kb.locked && <Pill icon="lock">{d.c.protected}</Pill>}
                  </div>
                  <div className="cap ellip" title={e.command}>{e.publisher ? e.publisher + ' · ' : ''}{fill(d.st.src[e.source], { hive })} · {d.st.scope[e.scope]}</div>
                  {msg && <div className={cx('cap note-line', !!kb.warn && 'warn-text')}>{kb.warn && <Icon name="warn" size={12} />}<span>{msg}</span></div>}
                </div>
                <div className="toggle-wrap">
                  <span className="cap">{e.enabled ? d.st.on : d.st.off}</span>
                  <Toggle on={e.enabled} disabled={!!kb.locked} label={fill(d.st.toggleStartup, { x: e.name })} onClick={() => s.previewStartup(e, e.members)} />
                </div>
              </div>
            );
          })}
        </div>
      )}
      {tab === 'servicios' && (
        <div className="setlist">
          <div className="cap" style={{ marginBottom: 4 }}>{d.st.svcNote}</div>
          {!s.services.data && <div className="row cap"><Spinner />{d.c.loading}</div>}
          {s.services.error && <Note tone="warn">{fill(d.c.error, { x: s.services.error })}</Note>}
          {services.map(v => {
            const kb = serviceKb(v);
            const msg = kb.locked ? d.st.svcKb[kb.locked] : kb.keep ? d.st.svcKb[kb.keep] : kb.warn ? d.st.svcKb[kb.warn] : kb.note ? d.st.svcKb[kb.note] : v.description;
            const isAuto = v.start === 'auto' || v.start === 'delayed';
            return (
              <div className={cx('setrow svc', !isAuto && 'off')} key={v.name}>
                <div className="app-ico"><Icon name="gear" /></div>
                <div className="min0">
                  <div className="row nowrap">
                    <span className="strong ellip">{v.display}</span>
                    <button type="button" className="info-btn" title={d.ex.what} aria-label={d.ex.what + ' ' + v.display} onClick={() => s.explain({ kind: 'service', name: v.display, exe: v.name, path: v.path, company: v.company, extra: v.description, local: (kb.locked ? d.st.svcKb[kb.locked] : kb.keep ? d.st.svcKb[kb.keep] : kb.warn ? d.st.svcKb[kb.warn] : kb.note ? d.st.svcKb[kb.note] : '') || undefined })}><Icon name="info" size={14} /></button>
                    {kb.locked && <Pill icon="lock">{d.c.protected}</Pill>}
                  </div>
                  <div className="cap ellip" title={v.path}><span className="mono">{v.name}</span>{v.company ? ' · ' + v.company : ''} · {v.running ? d.st.running : d.st.stopped}</div>
                  {msg && <div className={cx('cap note-line ellip2', !!(kb.keep || kb.warn) && 'warn-text')}>{(kb.keep || kb.warn) && <Icon name="warn" size={12} />}<span>{msg}</span></div>}
                </div>
                <div className="toggle-wrap">
                  <span className="cap">{d.st.start[v.start]}</span>
                  <Toggle on={isAuto} disabled={!!kb.locked} label={fill(d.st.toggleService, { x: v.display })} onClick={() => s.previewService(v)} />
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
