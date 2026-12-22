import { describe, expect, it } from 'vitest';
import { DICTS, LANGS, detectLang, fill, makeFmt } from './i18n';

describe('detectLang', () => {
  it('uses the first supported language in the list', () => {
    expect(detectLang(['fr-FR', 'es-CO', 'en-US'])).toBe('es');
    expect(detectLang(['ru-RU'])).toBe('ru');
    expect(detectLang(['EN_us'])).toBe('en');
  });
  it('falls back to English', () => {
    expect(detectLang([])).toBe('en');
    expect(detectLang(['de-DE', 'ja-JP'])).toBe('en');
  });
});

describe('fill', () => {
  it('replaces known keys and keeps unknown ones', () => {
    expect(fill('{n} files in {where}', { n: 3, where: 'C:' })).toBe('3 files in C:');
    expect(fill('{missing} stays', {})).toBe('{missing} stays');
    expect(fill('no keys')).toBe('no keys');
  });
});

// Collects every key path of a dictionary, so a missing translation is found at run time too
const keys = (o: unknown, prefix = ''): string[] =>
  o && typeof o === 'object' && !Array.isArray(o)
    ? Object.entries(o).flatMap(([k, v]) => keys(v, prefix + k + '.'))
    : [prefix];

describe('translations', () => {
  it.each(LANGS.filter((l) => l !== 'es'))('%s has exactly the keys of the Spanish base', (lang) => {
    expect(keys(DICTS[lang]).sort()).toEqual(keys(DICTS.es).sort());
  });
  it.each(LANGS)('%s has no empty text', (lang) => {
    const empty = keys(DICTS[lang]).filter((k) => {
      const path = k.split('.').filter(Boolean);
      const v = path.reduce<unknown>((o, p) => (o as Record<string, unknown>)[p], DICTS[lang]);
      return v === '';
    });
    expect(empty).toEqual([]);
  });
});

describe('number formatting (English)', () => {
  const f = makeFmt(DICTS.en);
  it('formats sizes with the right unit', () => {
    expect(f.size(null)).toBe('—');
    expect(f.size(0)).toContain('MB');
    expect(f.size(5 * 1024 ** 3)).toContain('GB');
    expect(f.size(5 * 1024 ** 2)).toContain('MB');
    expect(f.size(2048)).toContain('KB');
  });
  it('formats percentages and counts', () => {
    expect(f.pct(96)).toBe('96%');
    expect(f.num(1234567)).toBe('1,234,567');
  });
  it('picks plural forms', () => {
    expect(f.pl({ one: 'file', other: 'files' }, 1)).toBe('file');
    expect(f.pl({ one: 'file', other: 'files' }, 2)).toBe('files');
  });
  it('joins lists', () => {
    expect(f.list([])).toBe('');
    expect(f.list(['a'])).toBe('a');
    expect(f.list(['a', 'b', 'c'])).toContain('a, b');
  });
});
