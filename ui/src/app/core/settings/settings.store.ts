import { Injectable, effect, signal } from '@angular/core';

const KEY = 'arauto.settings';

/** Padrão de nome de branch de um tipo (feature, fix…). */
export interface BranchPattern {
  type: string;
  pattern: string;
}

export interface BranchRules {
  /** {TITULO} em minúsculas, sem acentos e com hífens. */
  slugTitle: boolean;
  /** Corta o nome em 60 caracteres. */
  limit60: boolean;
}

export interface Settings {
  /** Reabrir as abas da última sessão ao iniciar. */
  reopenTabs: boolean;
  patterns: BranchPattern[];
  /** Tipo usado quando nenhum é escolhido. */
  defaultType: string;
  /** Valor de {PROJETO} por nome de repositório. */
  projectKeys: Record<string, string>;
  rules: BranchRules;
}

export const DEFAULT_SETTINGS: Settings = {
  reopenTabs: true,
  patterns: [
    { type: 'feature', pattern: 'feature/{PROJETO}-{ISSUE}' },
    { type: 'fix', pattern: 'fix/{PROJETO}-{ISSUE}' },
    { type: 'chore', pattern: 'chore/{PROJETO}-{ISSUE}' },
    { type: 'docs', pattern: 'docs/{ISSUE}-{TITULO}' },
  ],
  defaultType: 'feature',
  projectKeys: {},
  rules: { slugTitle: true, limit60: true },
};

/** Valores das variáveis de um padrão; as ausentes saem do nome. */
export interface PatternVars {
  projeto?: string;
  issue?: string;
  titulo?: string;
  usuario?: string;
  data?: Date;
}

/** Texto em minúsculas, sem acentos, com hífens no lugar de espaços e símbolos. */
export function slug(text: string): string {
  return text
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
}

/** Chave sugerida para {PROJETO}: o nome do repositório em maiúsculas. */
export function suggestedKey(repoName: string): string {
  return repoName
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .replace(/[^A-Za-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .toUpperCase();
}

/**
 * Aplica as variáveis ao padrão. Variável sem valor some, junto com o
 * separador que sobraria (`feature/{PROJETO}-{ISSUE}` sem issue vira
 * `feature/ARAUTO-`, pronto para digitar o número).
 */
export function applyPattern(pattern: string, vars: PatternVars, rules: BranchRules): string {
  const date = vars.data ?? new Date();
  const values: Record<string, string | undefined> = {
    PROJETO: vars.projeto,
    ISSUE: vars.issue,
    TITULO: vars.titulo && rules.slugTitle ? slug(vars.titulo) : vars.titulo,
    USUARIO: vars.usuario,
    DATA: `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`,
  };
  let out = pattern.replace(/\{([A-Z]+)\}/g, (all, name: string) =>
    name in values ? (values[name] ?? '') : all,
  );
  // Separadores repetidos de variáveis vazias no meio do nome.
  out = out.replace(/-{2,}/g, '-').replace(/\/-/g, '/');
  if (rules.limit60) out = out.slice(0, 60);
  return out;
}

/** Preferências do app, salvas no armazenamento local a cada mudança. */
@Injectable({ providedIn: 'root' })
export class SettingsStore {
  readonly value = signal<Settings>(load());

  constructor() {
    effect(() => localStorage.setItem(KEY, JSON.stringify(this.value())));
  }

  update(change: Partial<Settings>): void {
    this.value.update((s) => ({ ...s, ...change }));
  }

  projectKey(repoName: string): string {
    return this.value().projectKeys[repoName] || suggestedKey(repoName);
  }

  /** Nome inicial de uma branch do tipo, para o repositório. */
  branchName(type: string, repoName: string, vars: Omit<PatternVars, 'projeto'> = {}): string {
    const s = this.value();
    const p = s.patterns.find((x) => x.type === type);
    if (!p) return '';
    return applyPattern(p.pattern, { ...vars, projeto: this.projectKey(repoName) }, s.rules);
  }
}

function load(): Settings {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(KEY) ?? 'null');
    if (raw && typeof raw === 'object') {
      const s = { ...DEFAULT_SETTINGS, ...(raw as Partial<Settings>) };
      s.rules = { ...DEFAULT_SETTINGS.rules, ...s.rules };
      if (!Array.isArray(s.patterns)) s.patterns = DEFAULT_SETTINGS.patterns;
      return s;
    }
  } catch {
    // Valor corrompido: volta ao padrão.
  }
  return DEFAULT_SETTINGS;
}
