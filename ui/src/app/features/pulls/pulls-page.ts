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

import { labelColor } from '../../core/forge/issues.store';
import { PullsStore, checksSummary, latestReviews } from '../../core/forge/pulls.store';
import type { Check } from '../../core/ipc/bindings/Check';
import type { MergeMethod } from '../../core/ipc/bindings/MergeMethod';
import type { PullRequest } from '../../core/ipc/bindings/PullRequest';
import { RepoStore } from '../../core/repo/repo.store';
import { relativeDay } from '../../core/ui/format';
import { ProviderBadge, githubKind } from '../../core/ui/provider';
import { DiffView } from '../diff/diff-view';
import { autoMergeView } from './auto-merge';

const REVIEW_LABEL: Record<string, string> = {
  APPROVED: 'aprovou',
  CHANGES_REQUESTED: 'pediu alterações',
  DISMISSED: 'revisão descartada',
  COMMENTED: 'comentou',
};

const MERGE_LABEL: Record<MergeMethod, string> = {
  squash: 'Fazer squash e merge',
  merge: 'Fazer merge commit',
  rebase: 'Fazer rebase e merge',
};

/** Pull requests do GitHub: lista, conversa, commits, alterações, checks e merge. */
@Component({
  selector: 'app-pulls-page',
  templateUrl: './pulls-page.html',
  styleUrl: './pulls-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge, DiffView],
})
export class PullsPage {
  protected readonly store = inject(RepoStore);
  protected readonly pulls = inject(PullsStore);

  readonly connect = output();

  protected readonly githubKind = githubKind;
  protected readonly color = labelColor;
  protected readonly mergeLabel = MERGE_LABEL;

  protected readonly comment = signal('');
  protected readonly method = signal<MergeMethod>('squash');
  protected readonly deleteBranch = signal(true);
  /** Arquivos marcados como vistos, por PR. */
  protected readonly seen = linkedSignal<number | undefined, Set<string>>({
    source: () => this.pulls.current()?.number,
    computation: () => new Set<string>(),
  });

  protected readonly reviews = computed(() =>
    latestReviews(this.pulls.detail.value()?.reviews ?? []),
  );
  protected readonly pending = computed(() => {
    const d = this.pulls.detail.value();
    if (!d) return [];
    const done = new Set(this.reviews().map((r) => r.author));
    return d.requested_reviewers.filter((r) => !done.has(r));
  });
  protected readonly checks = computed(() =>
    checksSummary(this.pulls.detail.value()?.checks ?? []),
  );

  /** Texto e cor do estado de merge. */
  protected readonly mergeStatus = computed((): { text: string; tone: string } => {
    const d = this.pulls.detail.value();
    if (!d) return { text: '', tone: '' };
    const pr = d.pr;
    if (pr.state === 'merged') return { text: 'Merge já feito', tone: 'violet' };
    if (pr.state === 'closed') return { text: 'Fechado sem merge', tone: 'muted' };
    if (pr.draft) return { text: 'Rascunho: ainda não pode ir para merge', tone: 'muted' };
    switch (d.mergeable_state) {
      case 'clean':
        return { text: 'Pronto para merge', tone: 'success' };
      case 'dirty':
        return { text: 'Tem conflitos com a base', tone: 'danger' };
      case 'blocked':
        return { text: 'Bloqueado: faltam revisões ou checks obrigatórios', tone: 'warning' };
      case 'behind':
        return { text: 'A branch está atrás da base', tone: 'warning' };
      case 'unstable':
        return { text: 'Checks falhando, mas o merge é permitido', tone: 'warning' };
      default:
        return { text: 'O GitHub ainda está calculando…', tone: 'muted' };
    }
  });

  protected readonly canMerge = computed(() => {
    const d = this.pulls.detail.value();
    return (
      !!d &&
      d.pr.state === 'open' &&
      !d.pr.draft &&
      d.mergeable !== false &&
      d.mergeable_state !== 'blocked' &&
      d.mergeable_state !== 'dirty'
    );
  });

  protected readonly autoMerge = computed(() =>
    autoMergeView(this.pulls.detail.value(), this.pulls.capabilities.value()?.auto_merge ?? false),
  );

  protected readonly isMine = computed(
    () => this.pulls.detail.value()?.pr.author === this.store.account()?.login,
  );

  protected when(iso: string | undefined): string {
    return iso ? relativeDay(Date.parse(iso)) : '';
  }

  protected reviewText(state: string): string {
    return REVIEW_LABEL[state] ?? state.toLowerCase();
  }

  protected checkText(c: Check): string {
    if (c.status !== 'completed') return c.status === 'queued' ? 'na fila' : 'rodando';
    switch (c.conclusion) {
      case 'success':
        return '✓ ok';
      case 'failure':
      case 'timed_out':
        return '✗ falhou';
      case 'cancelled':
        return 'cancelado';
      case 'skipped':
        return 'pulado';
      default:
        return c.conclusion ?? '';
    }
  }

  protected checkTone(c: Check): string {
    if (c.status !== 'completed') return 'warning';
    if (c.conclusion === 'failure' || c.conclusion === 'timed_out') return 'danger';
    return c.conclusion === 'success' ? 'success' : 'muted';
  }

  protected stateLabel(pr: PullRequest): string {
    if (pr.state === 'merged') return 'Merge feito';
    if (pr.state === 'closed') return 'Fechado';
    return pr.draft ? 'Rascunho' : 'Aberto';
  }

  protected toggleSeen(path: string, on: boolean): void {
    this.seen.update((s) => {
      const next = new Set(s);
      if (on) next.add(path);
      else next.delete(path);
      return next;
    });
  }

  protected open(url: string | undefined): void {
    if (url?.startsWith('https://')) void openUrl(url);
  }

  protected async sendComment(): Promise<void> {
    const pr = this.pulls.current();
    const body = this.comment().trim();
    if (!pr || !body) return;
    if (await this.pulls.comment(pr.number, body)) this.comment.set('');
  }

  protected async requestChanges(): Promise<void> {
    const pr = this.pulls.current();
    const body = this.comment().trim();
    if (!pr || !body) return;
    if (await this.pulls.review(pr.number, 'request_changes', body)) this.comment.set('');
  }

  protected approve(): void {
    const pr = this.pulls.current();
    if (pr) void this.pulls.review(pr.number, 'approve', this.comment().trim());
  }

  protected toggleAutoMerge(): void {
    const pr = this.pulls.detail.value()?.pr;
    if (!pr) return;
    void this.pulls.setAutoMerge(pr, this.autoMerge().on ? null : this.method());
  }

  protected merge(): void {
    const pr = this.pulls.detail.value()?.pr;
    if (pr) void this.pulls.merge(pr, this.method(), this.deleteBranch());
  }
}
