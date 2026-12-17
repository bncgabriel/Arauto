import {
  THEME_TOKENS,
  type ThemeFile,
  isHexColor,
  parseTheme,
  readTheme,
  serializeTheme,
} from './theme-json';

/**
 * Tokens com valor hex no `:root` de `ui/src/styles.css` (51), copiados do arquivo.
 * O runner do Angular não entrega o CSS como texto aos testes, então a conferência é
 * com esta lista: se `styles.css` mudar, atualize-a aqui e em `THEME_TOKENS`.
 */
const STYLES_HEX_TOKENS = [
  '--chrome',
  '--sidebar',
  '--surface',
  '--surface-raised',
  '--surface-hover',
  '--border',
  '--border-strong',
  '--border-control',
  '--row-border',
  '--text',
  '--text-soft',
  '--text-dim',
  '--text-muted',
  '--text-faint',
  '--accent',
  '--accent-text',
  '--accent-soft',
  '--selection',
  '--selection-strong',
  '--selection-pill',
  '--success',
  '--success-bg',
  '--online',
  '--warning',
  '--warning-bg',
  '--pending',
  '--pending-bg',
  '--danger',
  '--danger-strong',
  '--danger-bg',
  '--violet',
  '--violet-bg',
  '--violet-border',
  '--lane-0',
  '--lane-1',
  '--lane-2',
  '--lane-3',
  '--lane-4',
  '--lane-5',
  '--lane-6',
  '--lane-7',
  '--diff-add',
  '--diff-add-text',
  '--diff-del',
  '--diff-del-text',
  '--diff-empty',
  '--surface-sunken',
  '--border-soft',
  '--tag-bg',
  '--dialog-bg',
  '--dialog-border',
];

describe('cores hex', () => {
  it('aceita #rgb, #rrggbb e #rrggbbaa, em qualquer caixa', () => {
    expect(isHexColor('#abc')).toBe(true);
    expect(isHexColor('#AABBCC')).toBe(true);
    expect(isHexColor('#aabbccdd')).toBe(true);
  });

  it('recusa o resto, inclusive injeção de CSS', () => {
    for (const bad of [
      'red',
      '#abcd',
      '#12345',
      '#ggg',
      'red; background:url(x)',
      'rgb(0,0,0)',
      'var(--x)',
      ' #abc',
      '',
      null,
      123,
    ]) {
      expect(isHexColor(bad)).toBe(false);
    }
  });
});

describe('tokens do tema', () => {
  it('batem com as cores hex do :root de styles.css', () => {
    expect([...THEME_TOKENS].sort()).toEqual([...STYLES_HEX_TOKENS].sort());
  });

  it('deixam de fora fontes, tamanho do código e cores derivadas em color-mix', () => {
    expect(THEME_TOKENS).not.toContain('--font-ui');
    expect(THEME_TOKENS).not.toContain('--font-mono');
    expect(THEME_TOKENS).not.toContain('--code-size');
    expect(THEME_TOKENS).not.toContain('--accent-hover');
    expect(THEME_TOKENS).not.toContain('--accent-border');
  });
});

describe('readTheme', () => {
  const base = { name: ' Oceano ', base: 'dark', tokens: { '--surface': '#001122' } };

  it('lê um tema válido sem avisos e tira espaços do nome', () => {
    expect(readTheme(base)).toEqual({
      theme: { name: 'Oceano', base: 'dark', tokens: { '--surface': '#001122' } },
      warnings: [],
    });
  });

  it('ignora token desconhecido com aviso e aplica o resto', () => {
    // JSON.parse cria `__proto__` como chave própria, como num arquivo real.
    const tokens = JSON.parse('{"--bg": "#ffffff", "--text": "#111111", "__proto__": "x"}');
    const r = readTheme({ ...base, tokens });
    expect(r.theme?.tokens).toEqual({ '--text': '#111111' });
    expect(r.warnings.length).toBe(2);
    expect(r.warnings[0]).toContain('--bg');
  });

  it('recusa cor que não é hex, com aviso, e mantém a válida', () => {
    const r = readTheme({
      ...base,
      tokens: { '--danger': 'red; background:url(x)', '--text': '#111111' },
    });
    expect(r.theme?.tokens).toEqual({ '--text': '#111111' });
    expect(r.warnings.length).toBe(1);
    expect(r.warnings[0]).toContain('--danger');
  });

  it('dá erro, sem tema, quando o arquivo não tem forma de tema', () => {
    for (const bad of [
      { ...base, name: '   ' },
      { ...base, name: undefined },
      { ...base, base: 'Dark' },
      { ...base, base: 'system' },
      { ...base, tokens: ['#fff'] },
      ['não', 'é', 'tema'],
      null,
      'texto',
    ]) {
      const r = readTheme(bad);
      expect(r.theme).toBeUndefined();
      expect(r.error).toBeTruthy();
    }
  });

  it('aceita tokens ausentes como vazio', () => {
    const r = readTheme({ name: 'Vazio', base: 'light' });
    expect(r.theme).toEqual({ name: 'Vazio', base: 'light', tokens: {} });
    expect(r.warnings).toEqual([]);
  });
});

describe('parseTheme e serializeTheme', () => {
  it('JSON quebrado vira erro, sem lançar exceção', () => {
    const r = parseTheme('{ "name": ');
    expect(r.theme).toBeUndefined();
    expect(r.error).toBeTruthy();
  });

  it('ida e volta: exportar e importar de volta dá o mesmo tema', () => {
    const t: ThemeFile = {
      name: 'Papel',
      base: 'light',
      tokens: { '--surface': '#fdfbf7', '--accent': '#1f9d6b', '--text': '#222' },
    };
    const text = serializeTheme(t);
    expect(text.endsWith('\n')).toBe(true);
    expect(parseTheme(text).theme).toEqual(t);
  });
});
