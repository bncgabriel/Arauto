import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';

import { IssuesStore, labelColor } from '../../core/forge/issues.store';
import { defaultStart } from '../../core/repo/branch-name';
import { RepoStore } from '../../core/repo/repo.store';
import { SettingsStore } from '../../core/settings/settings.store';
import { ProviderBadge, githubKind } from '../../core/ui/provider';

/** Modelos de descrição; "Em branco" limpa o texto. */
export const ISSUE_TEMPLATES: { name: string; body: string }[] = [
  {
    name: 'Funcionalidade',
    body: '## Problema\n\n\n## Proposta\n\n\n## Critério de pronto\n- [ ] \n',
  },
  {
    name: 'Bug',
    body:
      '## O que aconteceu\n\n\n## Como reproduzir\n1. \n\n## O que era esperado\n\n\n' +
      '## Ambiente\n- Sistema: \n- Versão: \n',
  },
  { name: 'Em branco', body: '' },
];

/** Cria uma issue no GitHub e, se pedido, já a branch para ela. */
@Component({
  selector: 'app-new-issue',
  templateUrl: './new-issue.html',
  styleUrl: './new-issue.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
})
export class NewIssue {
  protected readonly store = inject(RepoStore);
  protected readonly issues = inject(IssuesStore);
  protected readonly settings = inject(SettingsStore);

  protected readonly templates = ISSUE_TEMPLATES;
  protected readonly githubKind = githubKind;
  protected readonly color = labelColor;

  protected readonly template = signal(ISSUE_TEMPLATES[0].name);
  protected readonly title = signal('');
  protected readonly body = signal(ISSUE_TEMPLATES[0].body);
  protected readonly assignMe = signal(true);
  protected readonly labels = signal<string[]>([]);
  protected readonly milestone = signal<number | undefined>(undefined);
  protected readonly branchAfter = signal(false);
  protected readonly type = signal(this.settings.value().defaultType);

  protected readonly preview = computed(() =>
    this.settings.branchName(this.type(), this.store.repo()?.name ?? '', {
      issue: '{nº}',
      titulo: this.title() || undefined,
    }),
  );

  protected pickTemplate(name: string): void {
    const t = ISSUE_TEMPLATES.find((x) => x.name === name);
    if (!t) return;
    this.template.set(name);
    this.body.set(t.body);
  }

  protected toggleLabel(name: string): void {
    this.labels.update((l) => (l.includes(name) ? l.filter((x) => x !== name) : [...l, name]));
  }

  protected setMilestone(value: string): void {
    this.milestone.set(value ? Number(value) : undefined);
  }

  protected async submit(): Promise<void> {
    const title = this.title().trim();
    const me = this.store.account()?.login;
    if (!title || this.store.busy()) return;
    const created = await this.issues.create({
      title,
      body: this.body(),
      labels: this.labels(),
      assignees: this.assignMe() && me ? [me] : [],
      milestone: this.milestone(),
    });
    if (!created) return;
    if (this.branchAfter()) {
      const name = this.settings.branchName(this.type(), this.store.repo()?.name ?? '', {
        issue: String(created.number),
        titulo: created.title,
      });
      const refs = this.store.status()?.refs ?? [];
      if (await this.issues.startBranch(name, defaultStart(refs, this.store.forge()?.remote))) {
        this.store.view.set('history');
        return;
      }
    }
    this.store.view.set('issues');
  }
}
