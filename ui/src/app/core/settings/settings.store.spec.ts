import { TestBed } from '@angular/core/testing';

import { exactTime, relativeTime } from '../ui/format';
import type { ThemeFile } from './theme-json';
import {
  DEFAULT_SETTINGS,
  SettingsStore,
  applyPattern,
  slug,
  suggestedKey,
} from './settings.store';

const rules = { slugTitle: true, limit60: true };

describe('padrões de branch', () => {
  it('troca as variáveis', () => {
    expect(
      applyPattern('feature/{PROJETO}-{ISSUE}', { projeto: 'ARAUTO', issue: '31' }, rules),
    ).toBe('feature/ARAUTO-31');
  });

  it('sem issue, deixa o nome pronto para digitar o número', () => {
    expect(applyPattern('feature/{PROJETO}-{ISSUE}', { projeto: 'ARAUTO' }, rules)).toBe(
      'feature/ARAUTO-',
    );
  });

  it('sem variável no começo, não sobra hífen depois da barra', () => {
    expect(applyPattern('docs/{ISSUE}-{TITULO}', { titulo: 'Traduzir mensagens' }, rules)).toBe(
      'docs/traduzir-mensagens',
    );
  });

  it('converte o título e corta em 60 caracteres', () => {
    const titulo = 'Ação muito longa '.repeat(8);
    const out = applyPattern('docs/{ISSUE}-{TITULO}', { issue: '19', titulo }, rules);
    expect(out.length).toBe(60);
    expect(out.startsWith('docs/19-acao-muito-longa-')).toBe(true);
  });

  it('respeita as regras desligadas', () => {
    const out = applyPattern(
      'x/{TITULO}',
      { titulo: 'Olá Mundo' },
      { slugTitle: false, limit60: false },
    );
    expect(out).toBe('x/Olá Mundo');
  });

  it('usa a data no formato ano-mês-dia', () => {
    expect(applyPattern('rel/{DATA}', { data: new Date(2026, 11, 6) }, rules)).toBe(
      'rel/2026-12-06',
    );
  });

  it('mantém variáveis desconhecidas', () => {
    expect(applyPattern('a/{OUTRA}', {}, rules)).toBe('a/{OUTRA}');
  });

  it('sugere a chave do projeto', () => {
    expect(suggestedKey('site-docs')).toBe('SITE-DOCS');
    expect(suggestedKey('Café app')).toBe('CAFE-APP');
    expect(slug('  Olá, Mundo!  ')).toBe('ola-mundo');
  });
});

describe('SettingsStore', () => {
  beforeEach(() => localStorage.clear());

  it('corrige valores salvos fora do intervalo', () => {
    localStorage.setItem(
      'arauto.settings',
      JSON.stringify({ fetchMinutes: 0.2, codeSize: 99, accent: 'red' }),
    );
    const s = TestBed.inject(SettingsStore).value();
    expect(s.fetchMinutes).toBe(1);
    expect(s.codeSize).toBe(18);
    expect(s.accent).toBe(DEFAULT_SETTINGS.accent);
  });

  it('aplica tema, densidade e cor de destaque no documento', () => {
    const store = TestBed.inject(SettingsStore);
    store.update({ theme: 'light', density: 'compact', accent: '#7c5cff', codeSize: 15 });
    TestBed.tick();
    const root = document.documentElement;
    expect(root.dataset['theme']).toBe('light');
    expect(root.dataset['density']).toBe('compact');
    expect(root.style.getPropertyValue('--accent')).toBe('#7c5cff');
    expect(root.style.getPropertyValue('--code-size')).toBe('15px');
  });

  it('troca as datas relativas pelas exatas', () => {
    const store = TestBed.inject(SettingsStore);
    const t = Date.now() / 1000 - 7200;
    store.update({ dateStyle: 'relative' });
    TestBed.tick();
    expect(relativeTime(t)).toBe('há 2 horas');
    store.update({ dateStyle: 'absolute' });
    TestBed.tick();
    expect(relativeTime(t)).toBe(exactTime(t));
  });
});

describe('temas importados', () => {
  const mar: ThemeFile = { name: 'Mar', base: 'light', tokens: { '--surface': '#fdfbf7' } };

  beforeEach(() => localStorage.clear());

  it('importar aplica as cores na hora e segue a base do tema', () => {
    const store = TestBed.inject(SettingsStore);
    store.importTheme(mar);
    TestBed.tick();
    const root = document.documentElement;
    expect(store.value().activeTheme).toBe('Mar');
    expect(root.dataset['theme']).toBe('light');
    expect(root.style.getPropertyValue('--surface')).toBe('#fdfbf7');
  });

  it('excluir o tema em uso limpa a seleção e as cores do documento', () => {
    const store = TestBed.inject(SettingsStore);
    store.importTheme(mar);
    TestBed.tick();
    store.deleteTheme('Mar');
    TestBed.tick();
    expect(store.value().importedThemes).toEqual([]);
    expect(store.value().activeTheme).toBe('');
    expect(document.documentElement.style.getPropertyValue('--surface')).toBe('');
  });

  it('carregar descarta tema inválido salvo e seleção que não existe', () => {
    localStorage.setItem(
      'arauto.settings',
      JSON.stringify({
        importedThemes: [mar, { name: '', base: 'dark' }],
        activeTheme: 'Ruim',
      }),
    );
    const s = TestBed.inject(SettingsStore).value();
    expect(s.importedThemes).toEqual([mar]);
    expect(s.activeTheme).toBe('');
  });

  it('exportar sem tema importado devolve a base atual, sem sobrescritas', () => {
    const store = TestBed.inject(SettingsStore);
    store.update({ theme: 'light' });
    expect(store.currentTheme()).toEqual({ name: 'Tema atual', base: 'light', tokens: {} });
  });
});
