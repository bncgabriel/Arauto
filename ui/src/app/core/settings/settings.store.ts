import { DestroyRef, Injectable, computed, effect, inject, signal } from '@angular/core';

import { setDateStyle } from '../ui/format';
import { type Profile, profileFor } from './profiles';
import { THEME_TOKENS, type ThemeFile, readTheme } from './theme-json';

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

export type Theme = 'dark' | 'light' | 'system';
export type Density = 'comfortable' | 'compact';
export type DateStyle = 'relative' | 'absolute';
export type CodeFont = 'jetbrains' | 'system';
export type ProxyMode = 'system' | 'manual' | 'off';

/** Cores de destaque oferecidas (a primeira é a padrão). */
export const ACCENTS: [string, string][] = [
  ['#2f6fe4', 'Azul'],
  ['#7c5cff', 'Violeta'],
  ['#1f9d6b', 'Verde'],
  ['#d9822b', 'Laranja'],
  ['#d6407a', 'Rosa'],
];

export interface Settings {
  /** Reabrir as abas da última sessão ao iniciar. */
  reopenTabs: boolean;
  /** Pasta onde os clones são criados ('' = pasta pessoal). */
  cloneDir: string;
  /** Fetch periódico do repositório aberto. */
  autoFetch: boolean;
  fetchMinutes: number;
  /** Apagar no fetch as branches remotas que sumiram do servidor. */
  prune: boolean;
  /** Aviso do sistema quando um pipeline termina. */
  notifyPipelines: boolean;
  /** Só dos pipelines marcados para acompanhar (os seus, por padrão). */
  notifyOnlyWatched: boolean;
  theme: Theme;
  accent: string;
  density: Density;
  codeFont: CodeFont;
  /** Tamanho da fonte do código, em px. */
  codeSize: number;
  dateStyle: DateStyle;
  /** Rodar os hooks do repositório (pre-commit, commit-msg) no commit. */
  runHooks: boolean;
  /** Branch inicial de repositórios novos ('' = a do git). */
  defaultBranch: string;
  proxyMode: ProxyMode;
  proxyUrl: string;
  /** Hosts que não passam pelo proxy manual, separados por vírgula. */
  noProxy: string;
  /** Tempo limite das requisições, em segundos. */
  timeoutSecs: number;
  profiles: Profile[];
  patterns: BranchPattern[];
  /** Tipo usado quando nenhum é escolhido. */
  defaultType: string;
  /** Valor de {PROJETO} por nome de repositório. */
  projectKeys: Record<string, string>;
  rules: BranchRules;
  /** Temas importados de JSON. */
  importedThemes: ThemeFile[];
  /** Nome do tema importado em uso ('' = nenhum). */
  activeTheme: string;
}

export const DEFAULT_SETTINGS: Settings = {
  reopenTabs: true,
  cloneDir: '',
  autoFetch: true,
  fetchMinutes: 5,
  prune: true,
  notifyPipelines: true,
  notifyOnlyWatched: true,
  theme: 'dark',
  accent: ACCENTS[0][0],
  density: 'comfortable',
  codeFont: 'jetbrains',
  codeSize: 13,
  dateStyle: 'relative',
  runHooks: true,
  defaultBranch: 'main',
  proxyMode: 'system',
  proxyUrl: '',
  noProxy: 'localhost,127.0.0.1',
  timeoutSecs: 30,
  profiles: [],
  patterns: [
    { type: 'feature', pattern: 'feature/{PROJETO}-{ISSUE}' },
    { type: 'fix', pattern: 'fix/{PROJETO}-{ISSUE}' },
    { type: 'chore', pattern: 'chore/{PROJETO}-{ISSUE}' },
    { type: 'docs', pattern: 'docs/{ISSUE}-{TITULO}' },
  ],
  defaultType: 'feature',
  projectKeys: {},
  rules: { slugTitle: true, limit60: true },
  importedThemes: [],
  activeTheme: '',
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

  /** O sistema está no tema escuro (para o tema "Seguir o sistema"). */
  private readonly media =
    typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : undefined;
  private readonly systemDark = signal(this.media?.matches ?? true);

  /** Tema importado em uso, se houver. */
  readonly activeFile = computed(() =>
    this.value().importedThemes.find((t) => t.name === this.value().activeTheme),
  );

  /** Tema em uso, já resolvido. Tema importado em uso manda a própria base. */
  readonly appliedTheme = computed<'dark' | 'light'>(() => {
    const active = this.activeFile();
    if (active) return active.base;
    const t = this.value().theme;
    return t === 'system' ? (this.systemDark() ? 'dark' : 'light') : t;
  });

  constructor() {
    effect(() => localStorage.setItem(KEY, JSON.stringify(this.value())));

    const media = this.media;
    const onChange = (e: MediaQueryListEvent) => this.systemDark.set(e.matches);
    media?.addEventListener('change', onChange);
    inject(DestroyRef).onDestroy(() => media?.removeEventListener('change', onChange));

    // Aparência: atributos e variáveis no <html>, lidos pelo styles.css.
    effect(() => {
      const s = this.value();
      const root = document.documentElement;
      root.dataset['theme'] = this.appliedTheme();
      root.dataset['density'] = s.density;
      for (const token of THEME_TOKENS) root.style.removeProperty(token);
      root.style.setProperty('--accent', s.accent);
      root.style.setProperty('--code-size', `${s.codeSize}px`);
      if (s.codeFont === 'system') root.style.setProperty('--font-mono', 'ui-monospace, monospace');
      else root.style.removeProperty('--font-mono');
      const active = this.activeFile();
      if (active) {
        for (const [k, v] of Object.entries(active.tokens)) root.style.setProperty(k, v);
      }
      setDateStyle(s.dateStyle);
    });
  }

  update(change: Partial<Settings>): void {
    this.value.update((s) => ({ ...s, ...change }));
  }

  /** Importa (ou substitui pelo nome) um tema e já o coloca em uso. */
  importTheme(theme: ThemeFile): void {
    this.value.update((s) => ({
      ...s,
      importedThemes: [...s.importedThemes.filter((t) => t.name !== theme.name), theme],
      activeTheme: theme.name,
    }));
  }

  /** Seleciona um tema importado pelo nome (`''` volta ao tema padrão). */
  useTheme(name: string): void {
    this.update({ activeTheme: name });
  }

  /** Remove um tema importado; se estava em uso, volta ao tema padrão. */
  deleteTheme(name: string): void {
    this.value.update((s) => ({
      ...s,
      importedThemes: s.importedThemes.filter((t) => t.name !== name),
      activeTheme: s.activeTheme === name ? '' : s.activeTheme,
    }));
  }

  /** Tema pronto para exportar (o importado em uso, ou um esqueleto do tema atual). */
  currentTheme(): ThemeFile {
    return this.activeFile() ?? { name: 'Tema atual', base: this.appliedTheme(), tokens: {} };
  }

  /** Perfil em uso no repositório da pasta dada. */
  profileFor(repoPath: string | undefined): Profile | undefined {
    return repoPath ? profileFor(this.value().profiles, repoPath) : undefined;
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
  const s = loadRaw();
  s.fetchMinutes = clamp(Math.round(Number(s.fetchMinutes) || 5), 1, 120);
  s.timeoutSecs = clamp(Math.round(Number(s.timeoutSecs) || 30), 5, 300);
  if (!['system', 'manual', 'off'].includes(s.proxyMode)) s.proxyMode = 'system';
  if (!Array.isArray(s.profiles)) s.profiles = [];
  s.codeSize = clamp(Math.round(Number(s.codeSize) || 13), 10, 18);
  if (!/^#[0-9a-f]{6}$/i.test(s.accent)) s.accent = DEFAULT_SETTINGS.accent;
  // Pasta escolhida antes no diálogo de clone, quando ainda não era configuração.
  s.cloneDir ||= localStorage.getItem('arauto.cloneBase') ?? '';
  s.importedThemes = Array.isArray(s.importedThemes)
    ? s.importedThemes.map((t) => readTheme(t).theme).filter((t): t is ThemeFile => !!t)
    : [];
  if (
    typeof s.activeTheme !== 'string' ||
    !s.importedThemes.some((t) => t.name === s.activeTheme)
  ) {
    s.activeTheme = '';
  }
  return s;
}

function clamp(n: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, n));
}

function loadRaw(): Settings {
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
