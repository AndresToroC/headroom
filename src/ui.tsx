// Base components in Windows 11 style
import React, { useEffect, useMemo, useRef, useState } from 'react';
import { useI18n } from './i18n';
import type { Cat, ConsoleLine, Risk, Toast } from './types';

export const cx = (...a: (string | false | null | undefined)[]) => a.filter(Boolean).join(' ');
export const sum = <T,>(a: T[], f: (x: T) => number | null | undefined) => a.reduce((t, x) => t + (f(x) || 0), 0);
export const initials = (n: string) =>
  n.replace(/\(.*?\)/g, '').split(/[\s.\-+_]+/).filter(w => /^[A-ZÁÉÍÓÚÑА-ЯЁ0-9]/i.test(w)).slice(0, 2).map(w => w[0].toUpperCase()).join('') || (n[0] ?? '?').toUpperCase();

/* ---------- Line icons (Fluent style) ---------- */
const ICONS: Record<string, string> = {
  home: 'M4 10.2 12 4l8 6.2V19a1 1 0 0 1-1 1h-4.5v-5.5h-5V20H5a1 1 0 0 1-1-1z',
  disk: 'M3.5 8A2.5 2.5 0 0 1 6 5.5h12A2.5 2.5 0 0 1 20.5 8v8a2.5 2.5 0 0 1-2.5 2.5H6A2.5 2.5 0 0 1 3.5 16zM3.5 13h17M16.5 15.75h.01M13.5 15.75h.01',
  memory: 'M7 7h10v10H7zM10 3.5V7M14 3.5V7M10 17v3.5M14 17v3.5M3.5 10H7M3.5 14H7M17 10h3.5M17 14h3.5',
  power: 'M12 3.5v7.5M7.2 6.6a7 7 0 1 0 9.6 0',
  apps: 'M4.5 4.5h6v6h-6zM13.5 4.5h6v6h-6zM4.5 13.5h6v6h-6zM13.5 13.5h6v6h-6z',
  history: 'M4 12a8 8 0 1 0 2.4-5.7M4 4.5v3.5h3.5M12 8v4l2.8 1.8',
  settings: 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19.4 13.5a7.6 7.6 0 0 0 0-3l2-1.6-2-3.4-2.4 1a7.4 7.4 0 0 0-2.6-1.5L14 2.5h-4l-.4 2.5A7.4 7.4 0 0 0 7 6.5l-2.4-1-2 3.4 2 1.6a7.6 7.6 0 0 0 0 3l-2 1.6 2 3.4 2.4-1a7.4 7.4 0 0 0 2.6 1.5l.4 2.5h4l.4-2.5a7.4 7.4 0 0 0 2.6-1.5l2.4 1 2-3.4z',
  sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4',
  moon: 'M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z',
  monitor: 'M3.5 5h17v11h-17zM9 20h6M12 16v4',
  lock: 'M6.5 10.5h11v9h-11zM8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5',
  shield: 'M12 3.5 19 6v5.5c0 4.2-3 7.6-7 9-4-1.4-7-4.8-7-9V6z',
  chevron: 'M9.5 6l6 6-6 6',
  chevronDown: 'M6 9.5l6 6 6-6',
  chevronUp: 'M6 14.5l6-6 6 6',
  info: 'M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM12 11v5M12 8h.01',
  warn: 'M12 4 21 19.5H3zM12 10v4M12 16.8h.01',
  check: 'M5 12.5 10 17l9-9.5',
  close: 'M6 6l12 12M18 6 6 18',
  trash: 'M4.5 6.5h15M9.5 6.5v-2h5v2M6.5 6.5l1 13h9l1-13M10 10v6M14 10v6',
  play: 'M8 5.5v13l10.5-6.5z',
  refresh: 'M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4.5v4h-4',
  search: 'M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13zM15.5 15.5 20 20',
  undo: 'M9 7 5 11l4 4M5 11h9.5a4.5 4.5 0 0 1 0 9H12',
  folder: 'M3.5 7A1.5 1.5 0 0 1 5 5.5h4l2 2h8A1.5 1.5 0 0 1 20.5 9v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z',
  key: 'M8 10.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zM10.5 11.5 18 4M15 7l2.5 2.5M17.5 4.5 20 7',
  gear: 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 3v2.5M12 18.5V21M3 12h2.5M18.5 12H21M5.6 5.6l1.8 1.8M16.6 16.6l1.8 1.8M5.6 18.4l1.8-1.8M16.6 7.4l1.8-1.8',
  clock: 'M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM12 7.5V12l3 2',
  link: 'M10 14 20 4M14 4h6v6M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5',
  wall: 'M4 5h16v14H4zM4 9.7h16M4 14.3h16M10 5v4.7M15 9.7v4.6M9 14.3V19',
  layers: 'M12 4 20 8.5 12 13 4 8.5zM4 12.5 12 17l8-4.5M4 16 12 20.5 20 16',
  user: 'M12 4a3.8 3.8 0 1 0 0 7.6A3.8 3.8 0 0 0 12 4zM4.5 20a7.5 7.5 0 0 1 15 0',
  box: 'M12 3.5 19.5 7.5v9L12 20.5 4.5 16.5v-9zM4.5 7.5 12 11.5l7.5-4M12 11.5v9',
  globe: 'M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM3.5 12h17M12 3.5c2.5 2.5 3.5 5.5 3.5 8.5s-1 6-3.5 8.5c-2.5-2.5-3.5-5.5-3.5-8.5s1-6 3.5-8.5z',
  code: 'M8.5 7 3.5 12l5 5M15.5 7l5 5-5 5',
  language: 'M4 5.5h9M8.5 4v1.5M6 5.5c.5 3 2.5 5.5 5 6.5M11 5.5c-.5 3-2.5 5.5-5.5 7M13 20l4-9 4 9M14.3 17h5.4',
};

export function Icon({ name, size = 16, className }: { name: string; size?: number; className?: string }) {
  return (
    <svg className={cx('ico', className)} width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={ICONS[name] || ''} />
    </svg>
  );
}

export function AppMark({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true">
      <rect x="1" y="1" width="18" height="18" rx="5" fill="var(--accent)" />
      <rect x="5" y="5.5" width="10" height="2" rx="1" fill="var(--accent-fg)" />
      <rect x="5" y="9" width="6.5" height="2" rx="1" fill="var(--accent-fg)" opacity=".8" />
      <rect x="5" y="12.5" width="3" height="2" rx="1" fill="var(--accent-fg)" opacity=".6" />
    </svg>
  );
}

/* ---------- Controls ---------- */
type BtnProps = React.ButtonHTMLAttributes<HTMLButtonElement> & { variant?: 'standard' | 'accent' | 'subtle'; icon?: string | null };
export function Btn({ variant = 'standard', icon, children, className, ...p }: BtnProps) {
  return (
    <button type="button" className={cx('btn', variant, !children && 'icon-only', className)} {...p}>
      {icon && <Icon name={icon} />}{children}
    </button>
  );
}

export function Pill({ tone, icon, children, title }: { tone?: string; icon?: string; children: React.ReactNode; title?: string }) {
  return <span className={cx('pill', tone)} title={title}>{icon && <Icon name={icon} size={12} />}{children}</span>;
}

export function Toggle({ on, onClick, disabled, label, id }: { on: boolean; onClick: () => void; disabled?: boolean; label?: string; id?: string }) {
  return <button type="button" role="switch" id={id} aria-checked={on} aria-label={label} className="toggle" disabled={disabled} onClick={onClick} />;
}

export function RiskPill({ risk }: { risk: Risk }) {
  const { d } = useI18n();
  const tone = risk === 'bajo' ? 'ok' : risk === 'alto' ? 'bad' : 'warn';
  return <Pill tone={tone}>{d.risk[risk]}</Pill>;
}

export function Note({ tone, children }: { tone?: 'warn'; children: React.ReactNode }) {
  return <div className={cx('note', tone)}><Icon name={tone === 'warn' ? 'warn' : 'info'} /><div className="min0">{children}</div></div>;
}

export function Facts({ rows }: { rows: (false | null | undefined | '' | 0 | [string, React.ReactNode])[] }) {
  return (
    <dl className="facts">
      {rows.filter((r): r is [string, React.ReactNode] => !!r).map(([k, v], i) => (
        <React.Fragment key={i}><dt>{k}</dt><dd>{v}</dd></React.Fragment>
      ))}
    </dl>
  );
}

/** Headline figure of a preview; `bytes` in bytes */
export function Impact({ bytes, label }: { bytes: number | null; label: string }) {
  const { f } = useI18n();
  return <div className="impact">{bytes != null && <span className="big">{f.size(bytes)}</span>}<span className="sub">{label}</span></div>;
}

export function Result({ title, sub, tone }: { title: string; sub?: string; tone?: 'warn' | 'bad' }) {
  return (
    <div className={cx('result', tone)}>
      <div className="ring"><Icon name={tone ? 'warn' : 'check'} size={20} /></div>
      <div className="min0"><div className="result-t">{title}</div>{sub && <div className="cap">{sub}</div>}</div>
    </div>
  );
}

export function Progress({ value }: { value: number }) {
  return (
    <div className="progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(value * 100)}>
      <i style={{ width: Math.min(100, value * 100) + '%' }} />
    </div>
  );
}

export function Stat({ label, value, sub }: { label: string; value: React.ReactNode; sub?: string }) {
  return <div className="stat"><div className="cap">{label}</div><div className="stat-v">{value}</div>{sub && <div className="cap" title={sub}>{sub}</div>}</div>;
}

export function Spinner() { return <span className="spinner" />; }

/* ---------- Dialog (ContentDialog) ---------- */
export function Dialog({ title, children, footer, onClose, width = 600, busy }: {
  title: string; children: React.ReactNode; footer?: React.ReactNode; onClose?: () => void; width?: number; busy?: boolean;
}) {
  useEffect(() => {
    const h = (e: KeyboardEvent) => { if (e.key === 'Escape' && !busy && onClose) onClose(); };
    window.addEventListener('keydown', h);
    return () => window.removeEventListener('keydown', h);
  }, [busy, onClose]);
  return (
    <div className="smoke">
      <div className="dialog" role="dialog" aria-modal="true" aria-label={title} style={{ width: width + 'px' }}>
        <div className="dialog-body"><h2 className="dialog-title">{title}</h2>{children}</div>
        {footer && <div className="dialog-foot">{footer}</div>}
      </div>
    </div>
  );
}

/* ---------- Treemap (squarified) ---------- */
export interface Cell { id: string; label: string; size: number; cat: Cat; path?: string; note?: string; index?: number; expandable?: boolean; files?: number; kind?: number }
type Placed = Cell & { x: number; y: number; w: number; h: number; area: number };

function squarify(items: Cell[], W: number, H: number): Placed[] {
  const total = sum(items, i => i.size);
  if (!total || W <= 0 || H <= 0) return [];
  const scale = (W * H) / total;
  let rest = items.map(i => ({ ...i, area: i.size * scale, x: 0, y: 0, w: 0, h: 0 }));
  let x = 0, y = 0, w = W, h = H;
  const out: Placed[] = [];
  const worst = (row: Placed[], s: number) => {
    const t = sum(row, r => r.area);
    let mx = 0, mn = Infinity;
    row.forEach(r => { mx = Math.max(mx, r.area); mn = Math.min(mn, r.area); });
    return Math.max((s * s * mx) / (t * t), (t * t) / (s * s * mn));
  };
  while (rest.length) {
    const s = Math.min(w, h);
    const row = [rest[0]];
    let i = 1;
    while (i < rest.length && worst([...row, rest[i]], s) <= worst(row, s)) { row.push(rest[i]); i++; }
    rest = rest.slice(row.length);
    const t = sum(row, r => r.area);
    if (w >= h) {
      const cw = t / h; let cy = y;
      row.forEach(r => { const rh = r.area / cw; out.push({ ...r, x, y: cy, w: cw, h: rh }); cy += rh; });
      x += cw; w -= cw;
    } else {
      const rh = t / w; let cxx = x;
      row.forEach(r => { const rw = r.area / rh; out.push({ ...r, x: cxx, y, w: rw, h: rh }); cxx += rw; });
      y += rh; h -= rh;
    }
  }
  // Horizontal mirror: the unbroken-down block ends up on the right and identifiable items on the left
  return out.map(c => ({ ...c, x: W - c.x - c.w }));
}

export function Treemap({ cells, total, selected, onSelect, onOpen, children }: {
  cells: Cell[]; total: number; selected: string; onSelect: (id: string) => void; onOpen?: (c: Cell) => void; children?: React.ReactNode;
}) {
  const { f } = useI18n();
  const ref = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const min = total / 2000;
  const data = useMemo(() => squarify([...cells].filter(c => c.size > min).sort((a, b) => b.size - a.size), size.w, size.h), [cells, size, min]);
  return (
    <div className="treemap" ref={ref}>
      {data.filter(c => c.w >= 3 && c.h >= 3).map(c => {
        const tiny = c.w < 44 || c.h < 26, small = c.w < 96 || c.h < 48;
        return (
          <button type="button" key={c.id} className={cx('tm-cell', 'cat-' + c.cat, selected === c.id && 'sel', tiny && 'tiny')}
            style={{ left: c.x + 2, top: c.y + 2, width: Math.max(0, c.w - 4), height: Math.max(0, c.h - 4) }}
            onClick={() => onSelect(c.id)} onDoubleClick={() => onOpen && c.expandable && onOpen(c)}
            title={c.label + ' · ' + f.size(c.size)} aria-label={c.label + ', ' + f.size(c.size)}>
            {!tiny && <span className="tm-label">{c.label}</span>}
            {!small && <span className="tm-size">{f.size(c.size)} · {f.pct(c.size / total * 100)}</span>}
          </button>
        );
      })}
      {children}
    </div>
  );
}

/* ---------- RAM chart for the last minute ---------- */
export function Sparkline({ data }: { data: number[] }) {
  const { d } = useI18n();
  const W = 300, H = 56;
  const lo = Math.floor(Math.min(...data)) - 1, hi = Math.ceil(Math.max(...data)) + 1;
  const pts = data.map((v, i) => [i / (data.length - 1) * W, H - 4 - (v - lo) / (hi - lo) * (H - 8)]);
  const line = pts.map((p, i) => (i ? 'L' : 'M') + p[0].toFixed(1) + ' ' + p[1].toFixed(1)).join(' ');
  const last = pts[pts.length - 1];
  return (
    <div>
      <div className="spark-wrap">
        <svg className="spark" viewBox={'0 0 ' + W + ' ' + H} preserveAspectRatio="none" role="img" aria-label={d.ov.sparkAria}>
          <line x1="0" x2={W} y1={H / 2} y2={H / 2} className="grid" vectorEffect="non-scaling-stroke" />
          <path d={line + ' L' + W + ' ' + H + ' L0 ' + H + ' Z'} className="area" />
          <path d={line} className="line" vectorEffect="non-scaling-stroke" />
        </svg>
        <span className="spark-dot" style={{ top: (last[1] / H * 100) + '%' }} />
      </div>
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <span className="cap">{d.ov.lastMinute}</span>
        <span className="cap tabnum">{d.ov.range.replace('{lo}', String(lo)).replace('{hi}', String(hi))}</span>
      </div>
    </div>
  );
}

/* ---------- Notifications ---------- */
export function Toasts({ items, dismiss }: { items: Toast[]; dismiss: (id: number) => void }) {
  const { d } = useI18n();
  return (
    <div className="toasts" aria-live="polite">
      {items.map(t => (
        <div className="toast" key={t.id} role="status">
          <Icon name={t.icon || 'check'} className={t.tone} />
          <div className="toast-msg">{t.msg}</div>
          <Btn variant="subtle" className="sm" icon="close" aria-label={d.c.closeToast} onClick={() => dismiss(t.id)} />
        </div>
      ))}
    </div>
  );
}

/* ---------- Live console for an action ---------- */
export function Console({ lines, busy }: { lines: ConsoleLine[]; busy?: boolean }) {
  const { d } = useI18n();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => { const el = ref.current; if (el) el.scrollTop = el.scrollHeight; }, [lines.length]);
  return (
    <div className="console" ref={ref} role="log" aria-live="polite" aria-label={d.c.console}>
      {lines.map((l, i) => <div key={i} className={'cl ' + l.k}>{l.k === 'cmd' ? '> ' : ''}{l.text}</div>)}
      {busy && <div className="cl dim"><Spinner /></div>}
    </div>
  );
}

/* ---------- Checkbox with label ---------- */
export function Check({ checked, onChange, children, disabled, id }: { checked: boolean; onChange: (v: boolean) => void; children: React.ReactNode; disabled?: boolean; id?: string }) {
  return (
    <label className={cx('check', disabled && 'disabled')} htmlFor={id}>
      <input type="checkbox" id={id} checked={checked} disabled={disabled} onChange={e => onChange(e.target.checked)} />
      <span className="min0">{children}</span>
    </label>
  );
}
