import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  linkedSignal,
  output,
  signal,
} from '@angular/core';
import { openUrl } from '@tauri-apps/plugin-opener';

import { IssuesStore, labelColor } from '../../core/forge/issues.store';
import type { Issue } from '../../core/ipc/bindings/Issue';
import { branchNameError, defaultStart } from '../../core/repo/branch-name';
import { RepoStore } from '../../core/repo/repo.store';
import { SettingsStore } from '../../core/settings/settings.store';
import { relativeDay } from '../../core/ui/format';
import { ProviderBadge, githubKind } from '../../core/ui/provider';

/** Lista de issues do GitHub com o detalhe e "começar a trabalhar" ao lado. */
@Component({
  selector: 'app-issues-page',
  templateUrl: './issues-page.html',
  styleUrl: './issues-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
})
export class IssuesPage {
  protected readonly store = inject(RepoStore);
  protected readonly issues = inject(IssuesStore);
  protected readonly settings = inject(SettingsStore);

  /** Pede para conectar a conta do GitHub. */
  readonly connect = output();
  /** Pede a tela de configurações, nos padrões de branch. */
  readonly editPatterns = output();

  protected readonly githubKind = githubKind;
  protected readonly color = labelColor;

  protected readonly login = computed(() => this.store.account()?.login);
  protected readonly refs = computed(() => this.store.status()?.refs ?? []);
  protected readonly startRefs = computed(() =>
    this.refs().filter((r) => r.kind !== 'tag' && !r.name.endsWith('/HEAD')),
  );

  protected readonly type = signal(this.settings.value().defaultType);
  protected readonly branchName = linkedSignal(() => {
    const issue = this.issues.current();
    const repo = this.store.repo()?.name ?? '';
    if (!issue) return '';
    return this.settings.branchName(this.type(), repo, {
      issue: String(issue.number),
      titulo: issue.title,
      usuario: this.login(),
    });
  });
  protected readonly start = linkedSignal(() =>
    defaultStart(this.refs(), this.store.forge()?.remote),
  );
  protected readonly assignMe = signal(true);
  protected readonly nameError = computed(() => branchNameError(this.branchName(), this.refs()));

  protected readonly assignedToMe = computed(() => {
    const me = this.login();
    return !!me && !!this.issues.current()?.assignees.includes(me);
  });

  protected when(iso: string): string {
    return relativeDay(Date.parse(iso));
  }

  protected select(issue: Issue): void {
    this.issues.selected.set(issue.number);
  }

  protected setText(text: string): void {
    this.issues.filter.update((f) => ({ ...f, text }));
  }

  protected setLabel(label: string): void {
    this.issues.filter.update((f) => ({ ...f, label: label || undefined }));
  }

  protected setMilestone(milestone: string): void {
    this.issues.filter.update((f) => ({ ...f, milestone: milestone || undefined }));
  }

  protected open(url: string): void {
    if (url.startsWith('https://')) void openUrl(url);
  }

  protected async startWork(): Promise<void> {
    const issue = this.issues.current();
    const name = this.branchName().trim();
    if (!issue || !name || this.nameError()) return;
    if (!(await this.issues.startBranch(name, this.start()))) return;
    if (this.assignMe() && !this.assignedToMe()) await this.issues.assignToMe(issue.number);
    this.store.view.set('history');
  }
}
