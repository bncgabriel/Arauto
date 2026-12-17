import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  model,
  output,
  signal,
} from '@angular/core';

import { open as openDialog } from '@tauri-apps/plugin-dialog';

import { AccountsStore } from '../../core/forge/accounts.store';
import { AvatarCache } from '../../core/graph/avatars';
import { RepoStore } from '../../core/repo/repo.store';
import { TrustStore } from '../../core/repo/trust.store';
import { trustedEntry } from '../../core/repo/trust';
import {
  ACCENTS,
  applyPattern,
  type BranchPattern,
  type Density,
  type Theme,
  SettingsStore,
  slug,
  suggestedKey,
} from '../../core/settings/settings.store';
import { parseTheme, serializeTheme } from '../../core/settings/theme-json';
import { exactTime } from '../../core/ui/format';
import { ProviderBadge } from '../../core/ui/provider';
import { GitSettings } from './git-settings';
import { ProfilesSettings } from './profiles-settings';
import { NetworkSettingsSection } from './network-settings';

export type SettingsSection =
  | 'geral'
  | 'contas'
  | 'perfis'
  | 'git'
  | 'branches'
  | 'aparencia'
  | 'atalhos'
  | 'rede'
  | 'confianca';

const SHORTCUTS: [string, string][] = [
  ['Ctrl K', 'Buscar e comandos (command palette)'],
  ['Ctrl P', 'Alternar repositório'],
  ['Ctrl 1 … 9', 'Ir para a aba'],
  ['Ctrl O', 'Abrir repositório'],
  ['Ctrl Shift O', 'Clonar repositório'],
  ['Ctrl Alt N', 'Novo repositório'],
  ['Ctrl B', 'Nova branch'],
  ['Ctrl Z', 'Desfazer a última operação'],
  ['Ctrl Shift Z', 'Refazer'],
  ['Ctrl ,', 'Configurações'],
  ['Ctrl Enter', 'Fazer commit (na caixa de mensagem)'],
  ['Ctrl Q', 'Sair'],
];

/** Tela de configurações, com as seções na lateral. */
@Component({
  selector: 'app-settings-page',
  templateUrl: './settings-page.html',
  styleUrl: './settings-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge, GitSettings, NetworkSettingsSection, ProfilesSettings],
  host: { '(document:keydown.escape)': 'closed.emit()' },
})
export class SettingsPage {
  protected readonly settings = inject(SettingsStore);
  protected readonly accounts = inject(AccountsStore);
  protected readonly avatars = inject(AvatarCache);
  private readonly store = inject(RepoStore);
  protected readonly trust = inject(TrustStore);
  protected readonly entry = trustedEntry;

  constructor() {
    void this.trust.load();
  }

  readonly section = model<SettingsSection>('branches');
  readonly version = input<string>();
  readonly closed = output();

  protected readonly shortcuts = SHORTCUTS;
  protected readonly sections: [SettingsSection, string][] = [
    ['geral', 'Geral'],
    ['contas', 'Contas e instâncias'],
    ['perfis', 'Perfis'],
    ['git', 'Git e assinatura'],
    ['branches', 'Padrões de branch'],
    ['aparencia', 'Aparência e idioma'],
    ['atalhos', 'Atalhos'],
    ['rede', 'Rede e certificados'],
    ['confianca', 'Repositórios confiáveis'],
  ];

  protected readonly fetchIntervals = [1, 5, 10, 15, 30, 60];
  protected readonly accents = ACCENTS;
  protected readonly themes: [Theme, string][] = [
    ['dark', 'Escuro'],
    ['light', 'Claro'],
    ['system', 'Seguir o sistema'],
  ];
  protected readonly densities: [Density, string][] = [
    ['comfortable', 'Confortável'],
    ['compact', 'Compacta'],
  ];
  protected readonly sampleRelative = 'há 2 horas';
  protected readonly sampleExact = exactTime(Date.now() / 1000 - 7200);
  protected readonly themeFeedback = signal<{
    text: string;
    warnings: string[];
    error?: boolean;
  } | null>(null);

  protected async onThemeFile(event: Event): Promise<void> {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const res = parseTheme(await file.text());
    if (res.error || !res.theme) {
      this.themeFeedback.set({
        text: res.error ?? 'Tema inválido.',
        warnings: [],
        error: true,
      });
      return;
    }
    this.settings.importTheme(res.theme);
    this.themeFeedback.set({
      text: `Tema “${res.theme.name}” aplicado.`,
      warnings: res.warnings,
    });
  }

  protected exportTheme(): void {
    const theme = this.settings.currentTheme();
    const blob = new Blob([serializeTheme(theme)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${slug(theme.name) || 'tema'}.json`;
    a.click();
    URL.revokeObjectURL(url);
  }

  protected checked(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  protected async chooseCloneDir(): Promise<void> {
    const dir = await openDialog({ directory: true, title: 'Pasta padrão para clones' });
    if (typeof dir === 'string') this.settings.update({ cloneDir: dir });
  }

  /** Repositórios conhecidos (abas e recentes), para a chave do projeto. */
  protected readonly repos = computed(() => {
    const names = new Set([
      ...this.store.tabs().map((t) => t.name),
      ...this.store.recent().map((r) => r.name),
    ]);
    return [...names].sort();
  });

  protected example(p: BranchPattern): string {
    const repo = this.repos()[0] ?? 'arauto';
    return applyPattern(
      p.pattern,
      {
        projeto: this.settings.projectKey(repo),
        issue: '31',
        titulo: 'Suporte a milestone de grupo',
        usuario: this.accounts.github()?.login ?? 'voce',
      },
      this.settings.value().rules,
    );
  }

  protected setPattern(index: number, change: Partial<BranchPattern>): void {
    const patterns = this.settings
      .value()
      .patterns.map((p, i) => (i === index ? { ...p, ...change } : p));
    this.settings.update({ patterns });
  }

  protected addPattern(): void {
    const patterns = [
      ...this.settings.value().patterns,
      { type: 'novo', pattern: 'novo/{ISSUE}-{TITULO}' },
    ];
    this.settings.update({ patterns });
  }

  protected removePattern(index: number): void {
    const s = this.settings.value();
    const removed = s.patterns[index];
    const patterns = s.patterns.filter((_, i) => i !== index);
    const defaultType = removed?.type === s.defaultType ? (patterns[0]?.type ?? '') : s.defaultType;
    this.settings.update({ patterns, defaultType });
  }

  protected keyOf(repo: string): string {
    return this.settings.value().projectKeys[repo] ?? '';
  }

  protected suggested(repo: string): string {
    return suggestedKey(repo);
  }

  protected setKey(repo: string, key: string): void {
    const projectKeys = { ...this.settings.value().projectKeys };
    if (key.trim()) projectKeys[repo] = key.trim();
    else delete projectKeys[repo];
    this.settings.update({ projectKeys });
  }

  protected setRule(rule: 'slugTitle' | 'limit60', on: boolean): void {
    this.settings.update({ rules: { ...this.settings.value().rules, [rule]: on } });
  }
}
