import { useEffect, useState } from 'react';
import { DICTS, LANGS, fill, useI18n } from '../i18n';
import { useStore } from '../store';
import * as api from '../api';
import { Btn, Icon, Note, Pill, Spinner, Toggle } from '../ui';
import type { LangSetting, ThemeSetting, UpdateInfo } from '../types';

export function SettingsPage() {
  const { d } = useI18n();
  const s = useStore();
  const themes: [ThemeSetting, string, string][] = [['system', 'monitor', d.set.system], ['light', 'sun', d.set.light], ['dark', 'moon', d.set.dark]];
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [upd, setUpd] = useState<{ busy: boolean; info?: UpdateInfo; error?: string }>({ busy: false });
  const [key, setKey] = useState('');
  useEffect(() => { api.autostartGet().then(setAutostart).catch(() => setAutostart(false)); }, []);

  const toggleAutostart = () => {
    const next = !autostart;
    api.autostartSet(next).then(() => setAutostart(next), e => s.toast(fill(d.c.error, { x: String(e) }), { icon: 'warn', tone: 'warn' }));
  };
  const checkUpdate = () => {
    setUpd({ busy: true });
    api.updateCheck().then(info => setUpd({ busy: false, info }), e => setUpd({ busy: false, error: String(e) }));
  };
  const saveKey = () => {
    api.aiSetKey(key).then(() => { setKey(''); s.setAiOn(true); s.toast(d.set.aiSaved, { icon: 'key' }); }, e => s.toast(fill(d.c.error, { x: String(e) }), { icon: 'warn', tone: 'warn' }));
  };
  const removeKey = () => {
    api.aiSetKey('').then(() => { s.setAiOn(false); s.toast(d.set.aiRemoved, { icon: 'key' }); }, () => {});
  };

  const h = s.helper;
  const helperState = !h ? '…' : h.running ? d.set.helperOn + (h.version ? ' · ' + h.version : '') : h.installed ? d.set.helperStopped : d.set.helperOff;
  const u = upd.info;

  return (
    <div className="page narrow">
      <div className="page-head"><div className="left"><h1>{d.set.title}</h1><span className="sub">{d.set.sub}</span></div></div>
      <div className="setlist">
        <div className="setrow svc">
          <div className="app-ico"><Icon name="language" /></div>
          <div className="min0">
            <label className="strong" htmlFor="set-lang">{d.set.language}</label>
            <div className="cap">{d.set.languageSub}</div>
          </div>
          <select id="set-lang" className="select" value={s.settings.language} onChange={e => s.updateSettings({ language: e.target.value as LangSetting })}>
            <option value="auto">{fill(d.set.auto, { x: DICTS[s.detected].name })}</option>
            {LANGS.map(l => <option key={l} value={l}>{DICTS[l].name}</option>)}
          </select>
        </div>
        <div className="setrow svc">
          <div className="app-ico"><Icon name="sun" /></div>
          <div className="min0">
            <div className="strong">{d.set.theme}</div>
            <div className="cap">{d.set.themeSub}</div>
          </div>
          <div className="seg" role="group" aria-label={d.set.theme}>
            {themes.map(([v, ic, lb]) => (
              <button type="button" key={v} aria-pressed={s.settings.theme === v} onClick={() => s.updateSettings({ theme: v })}>
                <Icon name={ic} size={14} />{lb}
              </button>
            ))}
          </div>
        </div>
        <div className="setrow svc">
          <div className="app-ico"><Icon name="monitor" /></div>
          <div className="min0">
            <label className="strong" htmlFor="set-tray">{d.set.window}</label>
            <div className="cap">{d.set.windowSub}</div>
          </div>
          <div className="toggle-wrap">
            <span className="cap">{s.settings.closeToTray ? d.st.on : d.st.off}</span>
            <Toggle id="set-tray" on={s.settings.closeToTray} label={d.set.window} onClick={() => s.updateSettings({ closeToTray: !s.settings.closeToTray })} />
          </div>
        </div>
        <div className="setrow svc">
          <div className="app-ico"><Icon name="power" /></div>
          <div className="min0">
            <label className="strong" htmlFor="set-auto">{d.set.autostart}</label>
            <div className="cap">{d.set.autostartSub}</div>
          </div>
          <div className="toggle-wrap">
            <span className="cap">{autostart ? d.st.on : d.st.off}</span>
            <Toggle id="set-auto" on={!!autostart} disabled={autostart == null} label={d.set.autostart} onClick={toggleAutostart} />
          </div>
        </div>
        <div className="setrow svc">
          <div className="app-ico"><Icon name="shield" /></div>
          <div className="min0">
            <div className="row nowrap"><span className="strong">{d.set.helper}</span><Pill tone={h?.running ? 'ok' : h?.installed ? 'warn' : undefined}>{helperState}</Pill></div>
            <div className="cap">{d.set.helperSub}</div>
            {h && !h.perMachine && !h.installed && <div className="cap note-line"><Icon name="info" size={12} /><span>{d.set.helperPerUser}</span></div>}
          </div>
          {h?.perMachine && !h.running && <Btn icon="shield" disabled={h.busy} onClick={s.installHelper}>{h.busy ? <Spinner /> : d.set.install}</Btn>}
        </div>
        <div className="setrow svc">
          <div className="app-ico"><Icon name="refresh" /></div>
          <div className="min0">
            <div className="strong">{d.set.updates}</div>
            <div className="cap">{d.set.updatesSub}</div>
            {u && !u.configured && <div className="cap">{d.set.notConfigured}</div>}
            {u?.configured && u.error && <div className="cap warn-text">{fill(d.set.updErr, { x: u.error })}</div>}
            {u?.configured && !u.error && !u.available && <div className="cap">{fill(d.set.upToDate, { v: u.current })}</div>}
            {u?.available && <div className="row nowrap"><Pill tone="accent">{fill(d.set.available, { v: u.latest ?? '' })}</Pill>{u.notes && <span className="cap ellip">{u.notes}</span>}</div>}
            {upd.error && <div className="cap warn-text">{fill(d.set.updErr, { x: upd.error })}</div>}
          </div>
          {u?.available && u.url
            ? <Btn variant="accent" icon="link" onClick={() => api.openUrl(u.url!)}>{d.set.download}</Btn>
            : <Btn icon="refresh" disabled={upd.busy} onClick={checkUpdate}>{upd.busy ? <Spinner /> : d.set.check}</Btn>}
        </div>
      </div>

      <section className="card card-pad stack">
        <div className="row nowrap"><Icon name="key" /><h3>{d.set.ai}</h3><Pill tone={s.aiOn ? 'ok' : undefined}>{s.aiOn ? d.set.aiOn : d.set.aiOff}</Pill></div>
        <div className="sub">{d.set.aiSub}</div>
        <div className="keyrow">
          <input type="password" autoComplete="off" spellCheck={false} placeholder={d.set.aiKeyPh} aria-label={d.set.aiKeyPh} value={key} onChange={e => setKey(e.target.value)} />
          <Btn variant="accent" disabled={key.trim().length < 20} onClick={saveKey}>{d.set.aiSave}</Btn>
          {s.aiOn && <Btn onClick={removeKey}>{d.set.aiRemove}</Btn>}
        </div>
        <Note>{d.set.aiPrivacy}</Note>
      </section>

      <section className="card card-pad stack">
        <h3>{d.set.about}</h3>
        <div className="sub">{fill(d.set.version, { v: s.sys.version })}</div>
        <div className="cap">{d.set.savedIn}</div>
        <div className="cap">{d.set.dataIn}</div>
      </section>
    </div>
  );
}
