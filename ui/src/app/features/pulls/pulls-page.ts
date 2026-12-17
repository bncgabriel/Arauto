import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  linkedSignal,
  output,
  signal,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { openUrl } from '@tauri-apps/plugin-opener';

import { labelColor } from '../../core/forge/issues.store';
import { PullsStore, checksSummary, latestReviews } from '../../core/forge/pulls.store';
import type { Check } from '../../core/ipc/bindings/Check';
import type { DiffSide } from '../../core/ipc/bindings/DiffSide';
import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { MergeMethod } from '../../core/ipc/bindings/MergeMethod';
import type { ReviewEvent } from '../../core/ipc/bindings/ReviewEvent';
import type { PullRequest } from '../../core/ipc/bindings/PullRequest';
import type { ReviewThread } from '../../core/ipc/bindings/ReviewThread';
import { RepoStore } from '../../core/repo/repo.store';
import { relativeDay } from '../../core/ui/format';
import { ProviderBadge, githubKind } from '../../core/ui/provider';
import { DiffView, type LineSlot } from '../diff/diff-view';
import {
  annexFor,
  anchorOf,
  lineKey,
  orphanThreads,
  suggestionBlock,
  type FileAnnex,
} from './review-anchor';

/** Linha onde a caixa de comentário está aberta. */
interface Composer {
  path: string;
  line: number;
  side: DiffSide;
  slot: string;
  /** Texto da linha, para o bloco de sugestão. */
  text: string;
}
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
  imports: [ProviderBadge, DiffView, NgTemplateOutlet],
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

  protected readonly composer = signal<Composer | undefined>(undefined);
  protected readonly composerText = signal('');
  /** Conversa em que a caixa de resposta está aberta. */
  protected readonly replyingTo = signal<string | undefined>(undefined);
  protected readonly replyText = signal('');

  protected readonly threadList = computed(() => this.pulls.threads.value() ?? []);
  protected readonly draftList = computed(() => {
    const n = this.pulls.current()?.number;
    return n === undefined ? [] : this.pulls.draftsOf(n);
  });
  /** Conversas e rascunhos agrupados por arquivo e linha. */
  protected readonly annexes = computed(() => {
    const files = this.pulls.detail.value()?.files ?? [];
    const threads = this.threadList();
    const drafts = this.draftList();
    return new Map<string, FileAnnex>(files.map((f) => [f.path, annexFor(f, threads, drafts)]));
  });
  protected readonly strayThreads = computed(() =>
    orphanThreads(this.pulls.detail.value()?.files ?? [], this.threadList()),
  );
  protected readonly lineKey = lineKey;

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

  /** Envia a revisão com os rascunhos; false se não há rascunho (vale o caminho antigo). */
  private async submitWithDrafts(event: ReviewEvent, body: string): Promise<boolean | undefined> {
    const d = this.pulls.detail.value();
    const pr = this.pulls.current();
    if (!d || !pr || !this.draftList().length) return undefined;
    return this.pulls.submitReview(pr.number, d.head_sha, event, body);
  }

  protected async sendComment(): Promise<void> {
    const pr = this.pulls.current();
    const body = this.comment().trim();
    if (!pr) return;
    const sent = await this.submitWithDrafts('comment', body);
    if (sent !== undefined) {
      if (sent) this.comment.set('');
      return;
    }
    if (!body) return;
    if (await this.pulls.comment(pr.number, body)) this.comment.set('');
  }

  protected async requestChanges(): Promise<void> {
    const pr = this.pulls.current();
    const body = this.comment().trim();
    if (!pr || (!body && !this.draftList().length)) return;
    const sent = await this.submitWithDrafts('request_changes', body);
    if (sent !== undefined) {
      if (sent) this.comment.set('');
      return;
    }
    if (await this.pulls.review(pr.number, 'request_changes', body)) this.comment.set('');
  }

  protected async approve(): Promise<void> {
    const pr = this.pulls.current();
    if (!pr) return;
    const body = this.comment().trim();
    const sent = await this.submitWithDrafts('approve', body);
    if (sent !== undefined) {
      if (sent) this.comment.set('');
      return;
    }
    void this.pulls.review(pr.number, 'approve', body);
  }

  /** Abre a caixa de comentário na linha clicada (com o rascunho dela, se já houver). */
  protected openComposer(file: FileDiff, slot: LineSlot): void {
    const line = file.hunks[slot.hunk]?.lines[slot.line];
    const a = line && anchorOf(file.path, line);
    if (!line || !a) return;
    const n = this.pulls.current()?.number;
    const existing =
      n === undefined
        ? undefined
        : this.pulls
            .draftsOf(n)
            .find((d) => d.path === a.path && d.line === a.line && d.side === a.side);
    this.composer.set({ ...a, slot: lineKey(slot), text: line.text });
    this.composerText.set(existing?.body ?? '');
  }

  protected composerAt(path: string, slot: LineSlot): boolean {
    const c = this.composer();
    return !!c && c.path === path && c.slot === lineKey(slot);
  }

  protected suggest(): void {
    const c = this.composer();
    if (!c) return;
    const current = this.composerText().trimEnd();
    const block = suggestionBlock(c.text);
    this.composerText.set(current ? `${current}\n\n${block}` : block);
  }

  protected saveDraft(): void {
    const c = this.composer();
    const n = this.pulls.current()?.number;
    const body = this.composerText().trim();
    if (!c || n === undefined || !body) return;
    this.pulls.addDraft(n, { path: c.path, line: c.line, side: c.side, body });
    this.closeComposer();
  }

  protected closeComposer(): void {
    this.composer.set(undefined);
    this.composerText.set('');
  }

  protected discardDraft(d: { path: string; line: number; side: DiffSide }): void {
    const n = this.pulls.current()?.number;
    if (n !== undefined) this.pulls.removeDraft(n, d);
  }

  protected openReply(t: ReviewThread): void {
    this.replyingTo.set(t.id);
    this.replyText.set('');
  }

  protected async sendReply(t: ReviewThread): Promise<void> {
    const pr = this.pulls.current();
    const root = t.comments[0];
    const body = this.replyText().trim();
    if (!pr || !root || !body) return;
    if (await this.pulls.reply(pr.number, root.id, body)) {
      this.replyingTo.set(undefined);
      this.replyText.set('');
    }
  }

  protected toggleResolved(t: ReviewThread): void {
    void this.pulls.resolve(t.id, !t.resolved);
  }

  /** Linha a mostrar na conversa: a atual, ou a de quando foi escrita. */
  protected threadLine(t: ReviewThread): number | undefined {
    return t.line ?? t.original_line;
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
