import { describe, expect, it } from 'vitest';
import { DICTS, LANGS, makeFmt } from './i18n';
import { LOG_ICON, logDetail, logTitle } from './logtext';
import type { LogEntry } from './types';

const kinds = Object.keys(LOG_ICON) as LogEntry['kind'][];
const entry = (kind: LogEntry['kind'], extra: Partial<LogEntry> = {}): LogEntry => ({ id: 1, at: 0, kind, ...extra });
const ctx = { version: '1.0.0', lang: 'en', user: 'bob' };

describe('activity log texts', () => {
  it.each(LANGS)('every kind has a title in %s, with no unfilled {placeholder}', (lang) => {
    for (const kind of kinds) {
      const t = logTitle(entry(kind, { name: 'Thing', root: 'C:\\', on: true }), DICTS[lang]);
      expect(t, kind).not.toBe('');
      expect(t, kind).not.toMatch(/\{\w+\}/);
    }
  });

  it('shows the error of a failed entry', () => {
    const d = DICTS.en;
    expect(logDetail(entry('recipe', { ok: false, error: 'exit 5' }), d, makeFmt(d), ctx)).toBe('exit 5');
  });

  it('fills the details of a scan', () => {
    const d = DICTS.en;
    const text = logDetail(entry('scan', { files: 1000, size: 5 * 1024 ** 3, ms: 4000, denied: 2 }), d, makeFmt(d), ctx);
    expect(text).not.toMatch(/\{\w+\}/);
    expect(text).toContain('1,000');
    expect(text).toContain('GB');
  });

  it('marks an MFT scan', () => {
    expect(logTitle(entry('scan', { root: 'C:\\', admin: true }), DICTS.en)).toContain('MFT');
  });

  it('uses the saved name when a recipe is unknown', () => {
    expect(logTitle(entry('recipe', { name: 'my-custom-recipe' }), DICTS.en)).toContain('my-custom-recipe');
  });
});
