// Languages: Windows language detection, number and date formatting, and plurals
import { createContext, useContext } from 'react';
import { es, type Dict } from './locales/es';
import { en } from './locales/en';
import { ru } from './locales/ru';
import type { Lang, Plural } from './types';

export const DICTS: Record<Lang, Dict> = { es, en, ru };
export const LANGS: Lang[] = ['es', 'en', 'ru'];

/** First supported language in the Windows preference list; English if none match */
export function detectLang(locales: string[]): Lang {
  for (const l of locales) {
    const base = l.toLowerCase().split(/[-_]/)[0];
    if (base === 'es' || base === 'en' || base === 'ru') return base;
  }
  return 'en';
}

/** Replaces {key} with its value */
export const fill = (s: string, v: Record<string, string | number> = {}) =>
  s.replace(/\{(\w+)\}/g, (m, k: string) => (k in v ? String(v[k]) : m));

export function makeFmt(d: Dict) {
  const nf1 = new Intl.NumberFormat(d.locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  const nf0 = new Intl.NumberFormat(d.locale, { maximumFractionDigits: 0 });
  const pf = new Intl.NumberFormat(d.locale, { style: 'percent', maximumFractionDigits: 0 });
  const pr = new Intl.PluralRules(d.locale);
  const strip = (s: string) => (d.stripDots ? s.replace(/\./g, '').replace(/ de /g, ' ') : s);
  const rtf = new Intl.RelativeTimeFormat(d.locale, { numeric: 'auto' });
  const gb = (v?: number | null) =>
    v == null
      ? '—'
      : v < 0.1
        ? nf0.format(Math.max(1, Math.round(v * 1024))) + ' ' + d.mb
        : (v >= 100 && Number.isInteger(v) ? nf0 : nf1).format(v) + ' ' + d.gb;
  return {
    gb,
    /** Size in bytes with the appropriate unit */
    size: (b?: number | null) => {
      if (b == null) return '—';
      const G = 1024 ** 3, M = 1024 ** 2;
      if (b >= 0.1 * G) return gb(b / G);
      if (b >= M) return nf0.format(b / M) + ' ' + d.mb;
      if (b > 0) return nf0.format(Math.max(1, b / 1024)) + ' ' + d.kb;
      return '0 ' + d.mb;
    },
    /** "3 minutes ago" from a timestamp in milliseconds */
    ago: (ms: number) => {
      const s = Math.round((Date.now() - ms) / 1000);
      if (s < 60) return rtf.format(-s, 'second');
      if (s < 3600) return rtf.format(-Math.round(s / 60), 'minute');
      if (s < 86400) return rtf.format(-Math.round(s / 3600), 'hour');
      return rtf.format(-Math.round(s / 86400), 'day');
    },
    pct: (v: number) => pf.format(v / 100),
    num: (v: number) => nf0.format(v),
    pl: (forms: Plural, n: number) => {
      const k = pr.select(n) as keyof Plural;
      return forms[k] ?? forms.other;
    },
    stamp: (ms: number) => {
      const dt = new Date(ms);
      return strip(dt.toLocaleDateString(d.locale, { day: 'numeric', month: 'short' })) + ' · ' +
        dt.toLocaleTimeString(d.locale, { hour: '2-digit', minute: '2-digit', hour12: false });
    },
    date: (s: string) => strip(new Date(s + 'T12:00:00').toLocaleDateString(d.locale, { day: 'numeric', month: 'short', year: 'numeric' })),
    list: (a: string[]) => (a.length < 2 ? a.join('') : a.slice(0, -1).join(', ') + d.and + a[a.length - 1]),
  };
}
export type Fmt = ReturnType<typeof makeFmt>;

export interface I18n { d: Dict; f: Fmt; lang: Lang }
export const I18nCtx = createContext<I18n>({ d: es, f: makeFmt(es), lang: 'es' });
export const useI18n = () => useContext(I18nCtx);
