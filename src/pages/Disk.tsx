import { useEffect, useMemo, useState } from 'react';
import { fill, useI18n } from '../i18n';
import { useStore } from '../store';
import * as api from '../api';
import { Btn, Icon, Note, Pill, Progress, RiskPill, Spinner, Treemap, cx, type Cell } from '../ui';
import { RECIPES, classify } from '../kb';
import type { Cat, Junk, NodeView } from '../types';

const ORDER: Cat[] = ['user', 'apps', 'sys', 'games', 'virt', 'junk', 'folder', 'files', 'denied', 'free'];
/** DISM has no detector: the reclaimable amount is only known when it finishes */
const DISM: Junk = { id: 'dism', found: true, size: 0, reclaim: 0, count: 0, denied: false, needsScan: false, paths: [], details: [] };

export function DiskPage() {
  const { d, f } = useI18n();
  const s = useStore();
  const [view, setView] = useState<'map' | 'list'>('map');
  const [path, setPath] = useState<number[]>([]);
  const [node, setNode] = useState<NodeView | null>(null);
  const [sel, setSel] = useState('');
  const drive = s.drive;
  const done = s.scan.state === 'done' && s.scan.summary && !s.scan.summary.cancelled ? s.scan.summary : null;
  const partial = s.scan.state === 'done' && s.scan.summary?.cancelled;

  // Load the current level of the scanned tree
  useEffect(() => {
    if (s.scan.state !== 'done') { setNode(null); return; }
    api.scanView(path).then(n => { setNode(n); if (n && !n.children.some(c => 'c' + c.index === sel)) setSel(n.children[0] ? 'c' + n.children[0].index : ''); });
  }, [path, s.scanVersion, s.scan.state]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { setPath([]); }, [s.scanVersion]);

  const depth = path.length;
  const admin = s.scan.admin;
  const usedOnDrive = drive ? drive.total - drive.free : 0;
  const deniedBytes = depth === 0 && node && drive ? Math.max(0, usedOnDrive - node.size) : 0;
  const cells: Cell[] = useMemo(() => {
    if (!node) return [];
    const out: Cell[] = node.children.map(c => ({
      id: 'c' + c.index, index: c.index, kind: c.kind, files: c.files, expandable: c.expandable,
      label: c.kind === 2 ? d.dk.looseName : c.name,
      size: c.size,
      cat: classify(c.name, c.kind, depth, node.name),
      path: c.kind === 2 ? node.path : node.path.replace(/\\$/, '') + '\\' + c.name,
      note: c.kind === 2 ? d.dk.looseNote : undefined,
    }));
    if (depth === 0 && drive) {
      // With a full read (MFT) the gap is not missing access but space used by the file system itself
      if (deniedBytes > drive.total * 0.002) {
        out.push(admin
          ? { id: 'denied', label: d.dk.metaName, size: deniedBytes, cat: 'sys', path: d.dk.metaPath, note: d.dk.metaNote }
          : { id: 'denied', label: d.dk.deniedName, size: deniedBytes, cat: 'denied', path: d.dk.deniedPath, note: fill(d.dk.deniedNote, { x: f.size(deniedBytes) }) });
      }
      out.push({ id: 'free', label: d.dk.freeName, size: drive.free, cat: 'free', path: d.dk.freePath, note: d.dk.freeNote });
    }
    return out;
  }, [node, depth, drive, d, deniedBytes, f, admin]);
  const total = cells.reduce((t, c) => t + c.size, 0) || 1;
  const item = cells.find(c => c.id === sel) ?? cells[0];
  const legend = ORDER.map(k => ({ k, size: cells.filter(c => c.cat === k).reduce((t, c) => t + c.size, 0) })).filter(l => l.size > 0);
  const open = (c: Cell) => { if (c.expandable && c.index != null) { setPath(p => [...p, c.index!]); } };
  const sorted = [...cells].sort((a, b) => b.size - a.size);
  const max = sorted[0]?.size ?? 1;

  const junk = (s.junk.data ?? []).filter(j => RECIPES[j.id]);
  const found = junk.filter(j => j.found && j.size > 0).sort((a, b) => (b.reclaim || b.size) - (a.reclaim || a.size));
  const notFound = junk.filter(j => !(j.found && j.size > 0) && j.id !== 'quarantine' && j.id !== 'pagefile');
  const custom = s.recipes.filter(r => r.custom);
  const progress = s.scan.progress;
  const driveName = drive ? drive.mount.replace(/\\$/, '') : '';

  return (
    <div className="page">
      <div className="page-head">
        <div className="left">
          <h1>{d.dk.title}</h1>
          {drive && <span className="sub">{driveName} · {fill(d.dk.driveSub, { fs: drive.fs, total: f.size(drive.total), free: f.size(drive.free) })}</span>}
        </div>
        <div className="row">
          {s.drives.length > 1 && (
            <div className="seg" role="group" aria-label={d.dk.drives}>
              {s.drives.map(x => <button type="button" key={x.mount} aria-pressed={x.mount === drive?.mount} disabled={s.scan.state === 'running'} onClick={() => s.setDriveMount(x.mount)}>{x.mount.replace(/\\$/, '')}</button>)}
            </div>
          )}
          {node && (
            <div className="seg" role="group" aria-label={d.dk.view}>
              <button type="button" aria-pressed={view === 'map'} onClick={() => setView('map')}>{d.dk.map}</button>
              <button type="button" aria-pressed={view === 'list'} onClick={() => setView('list')}>{d.dk.list}</button>
            </div>
          )}
          {s.scan.state === 'running'
            ? <Btn icon="close" onClick={s.cancelScan}>{d.dk.stop}</Btn>
            : <Btn variant={done ? 'standard' : 'accent'} icon="refresh" disabled={!drive} onClick={s.startScan}>{done ? d.dk.rescan : fill(d.dk.scan, { drive: driveName })}</Btn>}
        </div>
      </div>

      {s.scan.state === 'running' && (
        <section className="card card-pad stack">
          <div className="row nowrap"><Spinner /><strong>{fill(s.scan.admin ? d.dk.scanningAdmin : d.dk.scanning, { drive: driveName })}</strong>{s.scan.admin && <Pill icon="shield">MFT</Pill>}</div>
          {!s.scan.admin && <Progress value={progress && usedOnDrive ? Math.min(0.99, progress.bytes / usedOnDrive) : 0} />}
          {progress && !s.scan.admin && <span className="cap tabnum">{fill(d.dk.scanStats, { files: f.num(progress.files), size: f.size(progress.bytes), secs: Math.round(progress.elapsedMs / 1000) })}</span>}
          {progress && s.scan.admin && <span className="cap tabnum">{progress.note || '…'} · {Math.round(progress.elapsedMs / 1000)} s</span>}
        </section>
      )}

      {s.scan.state !== 'running' && !node && (
        <section className="card card-pad stack empty-scan">
          <Icon name="disk" size={28} />
          <h3>{d.dk.notScanned}</h3>
          <p className="sub" style={{ margin: 0 }}>{d.dk.scanHint}</p>
          {s.helper?.running && <div><Pill icon="shield">{d.dk.adminScan}</Pill></div>}
          {s.scan.error && <Note tone="warn">{fill(d.c.error, { x: s.scan.error })}</Note>}
          <div><Btn variant="accent" icon="refresh" disabled={!drive} onClick={s.startScan}>{fill(d.dk.scan, { drive: driveName })}</Btn></div>
        </section>
      )}

      {node && (
        <>
          {done && depth === 0 && deniedBytes > (drive?.total ?? 0) * 0.002 && !s.scan.admin && (
            <Note>
              <div className="stack">
                <span>{fill(d.dk.deniedNote, { x: f.size(deniedBytes) })}</span>
                {s.helper?.perMachine && !s.helper.running && <div><Btn icon="shield" onClick={s.installHelper}>{d.fl.installHelper}</Btn></div>}
              </div>
            </Note>
          )}
          {partial && <Note tone="warn">{d.dk.cancelled}</Note>}
          <div className="disk-grid">
            <section className="card">
              <div className="card-head">
                <div className="crumbs">
                  {node.crumbs.map((c, i) => (
                    <span key={i} className="row nowrap">
                      {i > 0 && <Icon name="chevron" size={12} />}
                      <button type="button" className="crumb" disabled={i === node.crumbs.length - 1} onClick={() => setPath(p => p.slice(0, i))}>{c}</button>
                    </span>
                  ))}
                </div>
                <div className="legend">{legend.map(l => <span key={l.k}><i className={'sw cat-' + l.k} />{d.cats[l.k]} {f.size(l.size)}</span>)}</div>
              </div>
              {view === 'map'
                ? <Treemap cells={cells} total={total} selected={item?.id ?? ''} onSelect={setSel} onOpen={open} />
                : (
                  <div className="list-view">
                    {sorted.map(c => (
                      <button type="button" key={c.id} className={cx('lv-row', item?.id === c.id && 'sel')} onClick={() => setSel(c.id)} onDoubleClick={() => open(c)}>
                        <i className={'sw cat-' + c.cat} />
                        <div className="min0"><div className="ellip strong">{c.label}</div><div className="mono cap ellip">{c.path}</div></div>
                        <div className="meter thin"><i className="used" style={{ width: c.size / max * 100 + '%' }} /></div>
                        <div className="num">{f.size(c.size)}</div>
                      </button>
                    ))}
                  </div>
                )}
              {s.scan.summary && <div className="tbl-foot cap">{fill(d.dk.scannedAt, { when: f.ago(s.scan.summary.finishedAt * 1000), files: f.num(s.scan.summary.files), secs: Math.round(s.scan.summary.elapsedMs / 1000) })}</div>}
            </section>
            {item && (
              <aside className="card card-pad detail" aria-label={d.dk.detailAria}>
                <div className="cap">{d.dk.selected}</div>
                <h2 className="break">{item.label}</h2>
                <div className="mono cap break">{item.path}</div>
                <div className="row"><span className="big">{f.size(item.size)}</span></div>
                <div className="cap">
                  {drive && fill(d.dk.ofDisk, { pct: f.pct(item.size / drive.total * 100) })}
                  {depth > 0 && node && ' · ' + fill(d.dk.ofParent, { pct: f.pct(item.size / node.size * 100), parent: node.name })}
                </div>
                <div className="row">
                  <Pill tone={item.cat === 'junk' ? 'warn' : undefined}>{d.cats[item.cat]}</Pill>
                  {item.kind === 1 && <Pill>{d.dk.bigFile}</Pill>}
                  {item.files != null && item.kind !== 1 && <Pill>{fill(d.dk.filesCount, { n: f.num(item.files) })}</Pill>}
                </div>
                {item.note && <p className="sub" style={{ margin: 0 }}>{item.note}</p>}
                {item.expandable && <div><Btn variant="accent" icon="folder" onClick={() => open(item)}>{d.dk.open}</Btn></div>}
                {depth > 0 && <div><Btn icon="chevronUp" onClick={() => setPath(p => p.slice(0, -1))}>{d.dk.up}</Btn></div>}
              </aside>
            )}
          </div>
        </>
      )}

      <section className="card">
        <div className="card-head">
          <div><h3>{d.dk.junk}</h3><div className="cap">{fill(d.dk.junkSub, { n: junk.length, m: found.length })}</div></div>
          <Btn icon="refresh" disabled={s.junk.busy} onClick={s.measureJunk}>{s.junk.busy ? <><Spinner />{d.ov.measuring}</> : d.dk.remeasure}</Btn>
        </div>
        <div>
          {!s.junk.data && s.junk.busy && <div className="jrow"><div className="opp-ico"><Spinner /></div><div className="cap">{d.ov.measuring}</div></div>}
          {found.map(j => {
            const meta = RECIPES[j.id];
            const t = d.rec[j.id];
            const close = j.id === 'browsers' ? j.details.map(x => x.label) : meta.close;
            return (
              <div className="jrow" key={j.id}>
                <div className="opp-ico junk"><Icon name={meta.icon} size={18} /></div>
                <div className="min0">
                  <div className="opp-title">
                    {t.name}<RiskPill risk={meta.risk} />
                    {meta.admin && <Pill icon="shield">{d.c.admin}</Pill>}
                    {close.length > 0 && <Pill>{fill(d.dk.closeApps, { apps: f.list(close) })}</Pill>}
                    {j.denied && <Pill tone="warn">{d.dk.partial}</Pill>}
                  </div>
                  <div className="mono cap ellip" title={j.paths.join('\n')}>{j.paths[0] ?? t.cmd}</div>
                </div>
                <div className="junk-size">
                  <strong>{f.size(j.reclaim || j.size)}</strong>
                  <span className="cap">{j.reclaim === 0 ? d.dk.compactable : j.reclaim < j.size ? fill(d.dk.ofSize, { x: f.size(j.size) }) : d.dk.recoverable}</span>
                </div>
                <div className="junk-act"><Btn icon={meta.admin ? 'shield' : null} onClick={() => s.previewRecipe(j)}>{d.dk.verbs[meta.verb]}</Btn></div>
              </div>
            );
          })}
          {s.junk.data && s.recipes.some(r => r.id === 'dism') && (
            <div className="jrow">
              <div className="opp-ico junk"><Icon name={RECIPES.dism.icon} size={18} /></div>
              <div className="min0">
                <div className="opp-title">{d.rec.dism.name}<RiskPill risk={RECIPES.dism.risk} /><Pill icon="shield">{d.c.admin}</Pill><Pill>{d.dk.maintenance}</Pill></div>
                <div className="mono cap ellip">{d.rec.dism.cmd}</div>
              </div>
              <div className="junk-size"><strong>—</strong><span className="cap">{d.dk.measuredAfter}</span></div>
              <div className="junk-act"><Btn icon="shield" onClick={() => s.previewRecipe(DISM)}>{d.dk.verbs.clean}</Btn></div>
            </div>
          )}
        </div>
        {s.junk.data && notFound.length > 0 && (
          <div className="tbl-foot cap">
            {fill(d.dk.notFound, { list: notFound.map(j => d.rec[j.id].name + (j.needsScan ? ' (' + d.dk.needsScan.toLowerCase() + ')' : '')).join(', ') })}
          </div>
        )}
      </section>

      {custom.length > 0 && (
        <section className="card">
          <div className="card-head"><div><h3>{d.dk.custom}</h3><div className="cap">{d.dk.customSub}</div></div></div>
          {custom.map(r => (
            <div className="jrow" key={r.id}>
              <div className="opp-ico junk"><Icon name={r.icon || 'code'} size={18} /></div>
              <div className="min0">
                <div className="opp-title">{r.name || r.id}<RiskPill risk={r.risk} />{r.steps.some(x => x.admin) && <Pill icon="shield">{d.c.admin}</Pill>}</div>
                <div className="mono cap ellip">{r.steps.map(x => x.line || x.op).join('  →  ')}</div>
              </div>
              <div />
              <div className="junk-act"><Btn icon="play" onClick={() => s.previewCustom(r)}>{d.dk.run}</Btn></div>
            </div>
          ))}
        </section>
      )}
    </div>
  );
}
