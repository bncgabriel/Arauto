import { applyPattern, slug, suggestedKey } from './settings.store';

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
