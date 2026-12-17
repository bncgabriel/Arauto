/** Tema importado: sobrescreve tokens de cor de styles.css. */
export interface ThemeFile {
  name: string;
  base: 'light' | 'dark';
  tokens: Record<string, string>;
}

/** Resultado da leitura: `theme` quando válido; `error` quando não dá para usar. */
export interface ThemeReading {
  theme?: ThemeFile;
  warnings: string[];
  error?: string;
}

/**
 * Tokens com valor hex no `:root` de styles.css. Ficam de fora os derivados em
 * `color-mix` (acompanham o destaque) e os que não são cor (fontes, tamanho).
 */
export const THEME_TOKENS: readonly string[] = [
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

const TOKEN_SET = new Set(THEME_TOKENS);
const HEX = /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i;

export function isHexColor(value: unknown): value is string {
  return typeof value === 'string' && HEX.test(value);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function fail(error: string): ThemeReading {
  return { warnings: [], error };
}

/**
 * Valida um objeto já lido do JSON. Token desconhecido e cor inválida saem com
 * aviso e não entram; o resto do tema é aplicado.
 */
export function readTheme(value: unknown): ThemeReading {
  if (!isRecord(value))
    return fail('O arquivo precisa ser um objeto JSON com name, base e tokens.');
  const name = typeof value['name'] === 'string' ? value['name'].trim() : '';
  if (!name) return fail('Falta o nome do tema.');
  const base = value['base'];
  if (base !== 'light' && base !== 'dark') return fail('A base precisa ser "light" ou "dark".');
  const raw = value['tokens'] ?? {};
  if (!isRecord(raw)) return fail('O campo tokens precisa ser um objeto.');

  const warnings: string[] = [];
  const tokens: Record<string, string> = {};
  for (const [key, color] of Object.entries(raw)) {
    if (!TOKEN_SET.has(key)) {
      warnings.push(`Token desconhecido ignorado: ${key}`);
    } else if (!isHexColor(color)) {
      warnings.push(`Cor inválida ignorada em ${key}: ${String(color).slice(0, 40)}`);
    } else {
      tokens[key] = color;
    }
  }
  return { theme: { name, base, tokens }, warnings };
}

/** Lê o texto de um arquivo de tema. JSON quebrado vira erro, nunca exceção. */
export function parseTheme(text: string): ThemeReading {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return fail('O arquivo não é um JSON válido.');
  }
  return readTheme(value);
}

export function serializeTheme(theme: ThemeFile): string {
  const { name, base, tokens } = theme;
  return `${JSON.stringify({ name, base, tokens }, null, 2)}\n`;
}
