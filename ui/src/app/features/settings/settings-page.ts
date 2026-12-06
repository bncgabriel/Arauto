import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  model,
  output,
} from '@angular/core';

import { AccountsStore } from '../../core/forge/accounts.store';
import { AvatarCache } from '../../core/graph/avatars';
import { RepoStore } from '../../core/repo/repo.store';
import {
  applyPattern,
  type BranchPattern,
  SettingsStore,
  suggestedKey,
} from '../../core/settings/settings.store';
import { ProviderBadge } from '../../core/ui/provider';

export type SettingsSection = 'geral' | 'contas' | 'branches' | 'atalhos';

const SHORTCUTS: [string, string][] = [
  ['Ctrl K', 'Buscar e comandos (command palette)'],
  ['Ctrl P', 'Alternar repositório'],
  ['Ctrl 1 … 9', 'Ir para a aba'],
  ['Ctrl O', 'Abrir repositório'],
  ['Ctrl Shift O', 'Clonar repositório'],
  ['Ctrl Alt N', 'Novo repositório'],
  ['Ctrl B', 'Nova branch'],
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
  imports: [ProviderBadge],
  host: { '(document:keydown.escape)': 'closed.emit()' },
})
export class SettingsPage {
  protected readonly settings = inject(SettingsStore);
  protected readonly accounts = inject(AccountsStore);
  protected readonly avatars = inject(AvatarCache);
  private readonly store = inject(RepoStore);

  readonly section = model<SettingsSection>('branches');
  readonly version = input<string>();
  readonly closed = output();

  protected readonly shortcuts = SHORTCUTS;
  protected readonly sections: [SettingsSection, string][] = [
    ['geral', 'Geral'],
    ['contas', 'Contas e instâncias'],
    ['branches', 'Padrões de branch'],
    ['atalhos', 'Atalhos'],
  ];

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
