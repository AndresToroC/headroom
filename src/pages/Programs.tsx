import { useEffect, useState } from 'react';
import { fill, useI18n } from '../i18n';
import { useStore } from '../store';
import { Btn, Icon, Note, Pill, Spinner, initials } from '../ui';
import { programKb } from '../kb';

export function ProgramsPage() {
  const { d, f } = useI18n();
  const s = useStore();
  const [q, setQ] = useState('');
  const [sort, setSort] = useState<'size' | 'name' | 'date'>('size');
  const [src, setSrc] = useState<'all' | 'desktop' | 'store'>('all');
  useEffect(() => { s.ensure('programs'); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const all = s.programs.data ?? [];
  const rows = all
    .filter(p => src === 'all' || (src === 'store' ? p.source === 'store' : p.source !== 'store'))
    .filter(p => !q || (p.name + ' ' + p.publisher).toLowerCase().includes(q.toLowerCase()))
    .sort((a, b) => sort === 'size' ? (b.size ?? -1) - (a.size ?? -1) || a.name.localeCompare(b.name)
      : sort === 'date' ? (b.date ?? '').localeCompare(a.date ?? '') : a.name.localeCompare(b.name, d.locale));
  const max = Math.max(1, ...all.map(p => p.size ?? 0));

  return (
    <div className="page">
      <div className="page-head">
        <div className="left"><h1>{d.pg.title}</h1>{s.programs.data && <span className="sub">{fill(d.pg.sub, { total: all.length })}</span>}</div>
        <div className="row">
          <div className="search">
            <Icon name="search" size={14} />
            <input id="prog-q" type="search" placeholder={d.pg.searchPh} value={q} onChange={e => setQ(e.target.value)} aria-label={d.pg.searchPh} />
          </div>
          <div className="seg" role="group" aria-label={d.pg.filter}>
            {(['all', 'desktop', 'store'] as const).map(k => <button type="button" key={k} aria-pressed={src === k} onClick={() => setSrc(k)}>{d.pg[k]}</button>)}
          </div>
          <div className="seg" role="group" aria-label={d.pg.sortBy}>
            {(['size', 'name', 'date'] as const).map(k => <button type="button" key={k} aria-pressed={sort === k} onClick={() => setSort(k)}>{d.pg[k]}</button>)}
          </div>
        </div>
      </div>
      <Note>{d.pg.note}</Note>
      <section className="card">
        {!s.programs.data && <div className="card-pad row cap"><Spinner />{d.c.loading}</div>}
        {s.programs.error && <div className="card-pad"><Note tone="warn">{fill(d.c.error, { x: s.programs.error })}</Note></div>}
        {s.programs.data && (
          <div className="tbl-wrap">
            <div className="tbl prog" role="table" aria-label={d.pg.tableAria}>
              <div className="tr th" role="row"><div>{d.pg.hProgram}</div><div>{d.pg.hVersion}</div><div>{d.pg.hSize}</div><div>{d.pg.hInstalled}</div><div>{d.pg.hSource}</div><div /></div>
              {rows.map(p => {
                const kb = programKb(p);
                return (
                  <div className="tr" role="row" key={p.id}>
                    <div className="app-cell">
                      <div className="app-ico">{initials(p.name)}</div>
                      <div className="min0"><div className="app-name"><span title={p.name}>{p.name}</span><button type="button" className="info-btn" title={d.ex.what} aria-label={d.ex.what + ' ' + p.name} onClick={() => s.explain({ kind: 'program', name: p.name, path: p.location, company: p.publisher, extra: (p.version ? 'version ' + p.version + ' · ' : '') + d.pg.src[p.source], local: kb.protected ? d.pg.kbProtected[kb.protected] : kb.shared ? d.pg.kbShared : undefined })}><Icon name="info" size={14} /></button></div><div className="app-desc">{p.publisher}</div></div>
                    </div>
                    <div className="cap tabnum ellip" title={p.version}>{p.version}</div>
                    <div className="wsbar">
                      {p.size != null ? <><div className="meter thin"><i className="used" style={{ width: p.size / max * 100 + '%' }} /></div><span className="num">{f.size(p.size)}</span></> : <span className="cap">—</span>}
                    </div>
                    <div className="cap tabnum">{p.date ? f.date(p.date) : '—'}</div>
                    <div className="row"><Pill>{d.pg.src[p.source]}</Pill>{kb.shared && <Pill tone="warn" title={d.pg.kbShared}>{d.pg.shared}</Pill>}</div>
                    <div className="act">
                      {kb.protected
                        ? <button type="button" className="locked" title={d.pg.kbProtected[kb.protected]} onClick={() => s.lockedInfo(p.name, d.pg.kbProtected[kb.protected!])}><Icon name="lock" size={14} />{d.c.protected}</button>
                        : <Btn className="sm" onClick={() => s.previewUninstall(p)}>{d.pg.uninstall}</Btn>}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        )}
        <div className="tbl-foot cap">{d.pg.foot}</div>
      </section>
    </div>
  );
}
