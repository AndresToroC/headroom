import { useState } from 'react';
import { fill, useI18n } from '../i18n';
import { useStore } from '../store';
import { Btn, Icon, Pill, RiskPill, Sparkline, Spinner, cx, sum } from '../ui';
import { RECIPES, isWsl, startupKb } from '../kb';
import { logTitle } from '../logtext';
import type { Risk } from '../types';

interface Opp { key: string; icon: string; tone: string; title: string; sub: string; risk: Risk; admin?: boolean; label: string; run: () => void }
const GB = 1024 ** 3;

export function Overview() {
  const { d, f } = useI18n();
  const s = useStore();
  const [info, setInfo] = useState(true);
  const drive = s.drive;
  const junk = (s.junk.data ?? []).filter(j => j.found && RECIPES[j.id]);
  const withReclaim = junk.filter(j => j.reclaim > 0).sort((a, b) => b.reclaim - a.reclaim);
  const recov = sum(withReclaim, j => j.reclaim);
  const driveName = drive ? drive.mount.replace(/\\$/, '') : 'C:';

  const list: Opp[] = withReclaim.slice(0, 4).map(j => {
    const meta = RECIPES[j.id];
    const old = j.details.find(x => x.label === 'old');
    const why = fill(d.rec[j.id].why, { x: f.size(j.size), n: f.num(j.id === 'temp' ? old?.count ?? 0 : j.count), old: f.size(old?.size ?? 0) });
    return { key: j.id, icon: meta.icon, tone: 'junk', title: d.rec[j.id].name, sub: why, risk: meta.risk, admin: meta.admin, label: fill(d.ov.release, { x: f.size(j.reclaim) }), run: () => s.previewRecipe(j) };
  });
  const docker = junk.find(j => j.id === 'docker' && j.size > GB);
  if (docker) list.splice(1, 0, { key: 'docker', icon: 'layers', tone: 'junk', title: d.rec.docker.name, sub: fill(d.rec.docker.why, { x: f.size(docker.size) }), risk: 'medio', admin: true, label: fill(d.ov.compactLbl, { x: f.size(docker.size) }), run: () => s.previewRecipe(docker) });
  const wsl = s.snap?.groups.find(isWsl);
  if (wsl && wsl.private > 0.5 * GB) list.push({ key: 'wsl', icon: 'memory', tone: 'ram', title: fill(d.ov.wslTitle, { x: f.size(wsl.private) }), sub: d.ov.wslSub, risk: 'bajo', label: fill(d.ov.releaseRam, { x: f.size(wsl.private) }), run: () => s.previewClose(wsl) });

  const snap = s.snap;
  const rUsed = snap ? snap.total - snap.available : 0;
  const rPct = snap ? rUsed / snap.total * 100 : 0;
  const [rt, rl] = rPct >= 85 ? ['bad', d.ov.high] : rPct >= 70 ? ['warn', d.ov.moderate] : ['ok', d.ov.normal];
  const top = snap ? snap.groups.filter(g => g.session === snap.session).sort((a, b) => b.private - a.private).slice(0, 3) : [];
  const startup = s.startup.data;
  const active = startup ? startup.filter(x => x.enabled) : [];
  const third = active.filter(x => !/microsoft/i.test(x.publisher) && !startupKb(x).locked);

  return (
    <div className="page">
      {info && (
        <div className="infobar">
          <Icon name="info" />
          <div className="min0"><strong>{d.ov.infoTitle}</strong> {d.ov.infoBody}</div>
          <Btn variant="subtle" icon="close" aria-label={d.c.closeNotice} onClick={() => setInfo(false)} />
        </div>
      )}
      <div className="page-head">
        <div className="left"><h1>{d.ov.title}</h1><span className="sub">{fill(d.ov.sub, { drive: driveName })}</span></div>
      </div>
      <div className="grid-2">
        <section className="card health" aria-label={d.ov.diskAria}>
          {drive ? (() => {
            const used = drive.total - drive.free, usedPct = used / drive.total * 100;
            const [dt, dl] = usedPct >= 90 ? ['bad', d.ov.critical] : usedPct >= 80 ? ['warn', d.ov.low] : ['ok', d.ov.healthy];
            return <>
              <div className="health-top"><h3>{fill(d.ov.diskTitle, { drive: driveName })}</h3><Pill tone={dt}>{fill(d.ov.fullPill, { status: dl, pct: f.pct(usedPct) })}</Pill></div>
              <div className="bignum">{f.size(drive.free)}<small>{fill(d.ov.freeOf, { total: f.size(drive.total) })}</small></div>
              <div className="meter lg">
                <i className="used" style={{ width: (used - recov) / drive.total * 100 + '%' }} />
                <i className="rec" style={{ width: recov / drive.total * 100 + '%' }} />
              </div>
              <div className="legend">
                <span><i className="sw used" />{fill(d.ov.used, { x: f.size(used - recov) })}</span>
                <span><i className="sw rec" />{fill(d.ov.recoverable, { x: f.size(recov) })}</span>
                <span><i className="sw free" />{fill(d.ov.free, { x: f.size(drive.free) })}</span>
              </div>
              <div className="health-foot">
                {s.junk.busy && !s.junk.data
                  ? <span className="row nowrap cap"><Spinner />{d.ov.measuring}</span>
                  : <span className="sub">{d.ov.withRecs} <strong>{fill(d.ov.freeAfter, { x: f.size(drive.free + recov) })}</strong> {fill(d.ov.fullAfter, { pct: f.pct((used - recov) / drive.total * 100) })}</span>}
                <Btn className="sm" onClick={() => s.go('disco')}>{d.ov.viewDisk}</Btn>
              </div>
            </>;
          })() : <div className="row cap"><Spinner />{d.c.loading}</div>}
        </section>
        <section className="card health" aria-label={d.ov.ramAria}>
          {snap ? <>
            <div className="health-top"><h3>{d.ov.ramTitle}</h3><Pill tone={rt}>{fill(d.ov.usePill, { status: rl, pct: f.pct(rPct) })}</Pill></div>
            <div className="bignum">{f.size(snap.available)}<small>{fill(d.ov.freeOf, { total: f.size(snap.total) })}</small></div>
            {s.ramHist.length > 1 && <Sparkline data={s.ramHist} />}
            <div className="health-foot">
              <span className="legend">{top.map(a => <span key={a.id}>{a.name} <strong className="tabnum">{f.size(a.private)}</strong></span>)}</span>
              <Btn className="sm" onClick={() => s.go('memoria')}>{d.ov.viewMemory}</Btn>
            </div>
          </> : <div className="row cap"><Spinner />{d.c.loading}</div>}
        </section>
      </div>
      <section className="card">
        <div className="card-head">
          <div><h3>{d.ov.opps}</h3><div className="cap">{d.ov.oppsSub}</div></div>
          {recov > 0 && <Pill tone="accent">{fill(d.ov.upTo, { x: f.size(recov) })}</Pill>}
        </div>
        <div className="opps">
          {s.junk.busy && !s.junk.data && <div className="opp"><div className="opp-ico"><Spinner /></div><div className="cap">{d.ov.measuring}</div></div>}
          {list.map((o, i) => (
            <div className="opp" key={o.key}>
              <div className={cx('opp-ico', o.tone)}><Icon name={o.icon} size={18} /></div>
              <div className="min0">
                <div className="opp-title">{o.title}<RiskPill risk={o.risk} />{o.admin && <Pill icon="shield">{d.c.admin}</Pill>}</div>
                <div className="opp-sub">{o.sub}</div>
              </div>
              <Btn variant={i === 0 ? 'accent' : 'standard'} onClick={o.run}>{o.label}</Btn>
            </div>
          ))}
          {s.junk.data && list.length === 0 && <div className="opp"><div className="opp-ico ok"><Icon name="check" size={18} /></div><div>{d.ov.noOpps}</div></div>}
        </div>
      </section>
      <div className="grid-2">
        <section className="card card-pad stack">
          <div className="health-top">
            <h3>{d.ov.startupTitle}</h3>
            {startup ? <Pill tone={third.length >= 5 ? 'warn' : 'ok'}>{fill(d.ov.activeEntries, { n: active.length })}</Pill> : <Spinner />}
          </div>
          {startup && <p className="sub" style={{ margin: 0 }}>{third.length ? fill(d.ov.thirdList, { list: third.slice(0, 8).map(x => x.name).join(', ') }) : d.ov.noThird}</p>}
          <div><Btn className="sm" onClick={() => s.go('inicio')}>{d.ov.reviewStartup}</Btn></div>
        </section>
        <section className="card card-pad stack">
          <div className="health-top"><h3>{d.ov.activity}</h3><Btn variant="subtle" className="sm" onClick={() => s.go('registro')}>{d.ov.viewAll}</Btn></div>
          <div className="mini-log">
            {s.log.slice(0, 4).map(e => (
              <div className="mini" key={e.id}>
                <Icon name="history" size={14} />
                <span className="ellip">{logTitle(e, d)}</span>
                <span className="cap tabnum">{f.stamp(e.at)}</span>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
