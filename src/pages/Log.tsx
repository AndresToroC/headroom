import { useState } from 'react';
import { useI18n } from '../i18n';
import { useStore } from '../store';
import { Btn, Console, Icon, Pill } from '../ui';
import { LOG_ICON, logDetail, logTitle } from '../logtext';

export function LogPage() {
  const { d, f, lang } = useI18n();
  const s = useStore();
  const [open, setOpen] = useState<number | null>(null);
  const ctx = { version: s.sys.version, lang, user: s.me };
  return (
    <div className="page">
      <div className="page-head">
        <div className="left"><h1>{d.lg.title}</h1><span className="sub">{d.lg.sub}</span></div>
      </div>
      <section className="card">
        <div className="tbl-wrap">
          <div className="tbl logt" role="table" aria-label={d.lg.tableAria}>
            <div className="tr th" role="row"><div>{d.lg.hDate}</div><div /><div>{d.lg.hAction}</div><div>{d.lg.hResult}</div></div>
            {s.log.map(e => {
              const detail = logDetail(e, d, f, ctx);
              const canUndo = !!e.undo && !e.undone && e.ok !== false;
              return (
                <div key={e.id}>
                  <div className="tr" role="row">
                    <div className="cap tabnum">{f.stamp(e.at)}</div>
                    <div className="opp-ico sm"><Icon name={LOG_ICON[e.kind]} size={16} /></div>
                    <div className="min0">
                      {e.lines?.length
                        ? <button type="button" className="link-like strong ellip" aria-expanded={open === e.id} onClick={() => setOpen(o => (o === e.id ? null : e.id))}>
                          <Icon name={open === e.id ? 'chevronDown' : 'chevron'} size={12} /> {logTitle(e, d)}
                        </button>
                        : <div className="strong ellip">{logTitle(e, d)}</div>}
                      <div className="cap ellip" title={detail}>{detail}</div>
                    </div>
                    <div className="log-undo">
                      {e.undone
                        ? <Pill icon="undo">{d.lg.undone}</Pill>
                        : e.kind === 'scanCancel'
                          ? <Pill tone="warn">{d.lg.stopped}</Pill>
                          : e.ok === false
                            ? <Pill tone="bad" icon="warn">{d.lg.failed}</Pill>
                            : <Pill tone="ok" icon="check">{d.lg.completed}</Pill>}
                      {canUndo && <Btn className="sm" icon="undo" onClick={() => s.previewUndo(e)}>{d.lg.undo}</Btn>}
                    </div>
                  </div>
                  {open === e.id && e.lines && <div className="log-lines"><Console lines={e.lines} /></div>}
                </div>
              );
            })}
            {s.log.length === 0 && <div className="tr"><div /><div /><div className="cap">{d.lg.empty}</div></div>}
          </div>
        </div>
      </section>
    </div>
  );
}
