import { Injectable, computed, inject, resource, signal } from '@angular/core';

import type { Check } from '../ipc/bindings/Check';
import type { IssueState } from '../ipc/bindings/IssueState';
import type { MergeMethod } from '../ipc/bindings/MergeMethod';
import type { NewPull } from '../ipc/bindings/NewPull';
import type { NewReviewComment } from '../ipc/bindings/NewReviewComment';
import type { PrReview } from '../ipc/bindings/PrReview';
import type { PullRequest } from '../ipc/bindings/PullRequest';
import type { ReviewEvent } from '../ipc/bindings/ReviewEvent';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';

/** Comentário na linha escrito e ainda não enviado. */
export type ReviewDraft = NewReviewComment;

/** Um rascunho por linha: a chave é arquivo, lado e número. */
export function draftKey(d: Pick<ReviewDraft, 'path' | 'side' | 'line'>): string {
  return `${d.path}\u0000${d.side}:${d.line}`;
}

/** Adiciona o rascunho ou, se já há um na mesma linha, troca o texto. */
export function upsertDraft(list: readonly ReviewDraft[], d: ReviewDraft): ReviewDraft[] {
  const key = draftKey(d);
  const at = list.findIndex((x) => draftKey(x) === key);
  if (at < 0) return [...list, d];
  return list.map((x, i) => (i === at ? d : x));
}

export function removeDraft(list: readonly ReviewDraft[], key: string): ReviewDraft[] {
  return list.filter((x) => draftKey(x) !== key);
}

export type PullTab = 'conversation' | 'commits' | 'changes' | 'checks';

/** Resumo dos checks: todos ok, algum falhou, ainda rodando ou nenhum. */
export function checksSummary(checks: readonly Check[]): {
  state: 'success' | 'failure' | 'pending' | 'none';
  passed: number;
  total: number;
} {
  const total = checks.length;
  if (!total) return { state: 'none', passed: 0, total };
  const ok = (c: Check) => ['success', 'neutral', 'skipped'].includes(c.conclusion ?? '');
  const passed = checks.filter(ok).length;
  if (checks.some((c) => c.status !== 'completed')) return { state: 'pending', passed, total };
  return { state: passed === total ? 'success' : 'failure', passed, total };
}

/** Última revisão de cada pessoa (a que vale), sem os simples comentários. */
export function latestReviews(reviews: readonly PrReview[]): PrReview[] {
  const byAuthor = new Map<string, PrReview>();
  for (const r of reviews) {
    if (r.state === 'COMMENTED') continue;
    byAuthor.set(r.author, r);
  }
  return [...byAuthor.values()];
}

/** Pull requests do repositório aberto no GitHub. */
@Injectable({ providedIn: 'root' })
export class PullsStore {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  readonly state = signal<IssueState>('open');
  /** Só os que pedem a minha revisão. */
  readonly toReview = signal(false);
  readonly selected = signal<number | undefined>(undefined);
  readonly tab = signal<PullTab>('conversation');
  private readonly version = signal(0);

  readonly ready = computed(() => !!this.store.forge() && !!this.store.account());

  readonly list = resource({
    params: () => {
      const repo = this.store.repo();
      if (!repo || !this.ready() || this.store.view() !== 'pulls') return undefined;
      return { repo: repo.id, prState: this.state(), v: this.version() };
    },
    loader: ({ params }) =>
      this.ipc.call('forge_pulls', { repo: params.repo, prState: params.prState }),
  });

  readonly shown = computed(() => {
    const me = this.store.account()?.login;
    const list = this.list.value() ?? [];
    return this.toReview() && me ? list.filter((p) => p.requested_reviewers.includes(me)) : list;
  });

  readonly reviewCount = computed(() => {
    const me = this.store.account()?.login;
    return me
      ? (this.list.value() ?? []).filter((p) => p.requested_reviewers.includes(me)).length
      : 0;
  });

  readonly current = computed<PullRequest | undefined>(() => {
    const list = this.shown();
    return list.find((p) => p.number === this.selected()) ?? list[0];
  });

  readonly detail = resource({
    params: () => {
      const repo = this.store.repo();
      const pr = this.current();
      return repo && pr && this.store.view() === 'pulls'
        ? { repo: repo.id, number: pr.number, v: this.version() }
        : undefined;
    },
    loader: ({ params }) =>
      this.ipc.call('forge_pull', { repo: params.repo, number: params.number }),
  });

  /** O que o provedor do repositório sabe fazer (merge automático, etc.). */
  readonly capabilities = resource({
    params: () => {
      const repo = this.store.repo();
      return repo && this.ready() && this.store.view() === 'pulls' ? { repo: repo.id } : undefined;
    },
    loader: ({ params }) => this.ipc.call('forge_capabilities', { repo: params.repo }),
  });

  /** Conversas de revisão do PR aberto; falhar aqui não impede de ler o PR. */
  readonly threads = resource({
    params: () => {
      const repo = this.store.repo();
      const pr = this.current();
      return repo && pr && this.store.view() === 'pulls' && this.tab() === 'changes'
        ? { repo: repo.id, number: pr.number, v: this.version() }
        : undefined;
    },
    loader: ({ params }) =>
      this.ipc.call('forge_pull_threads', { repo: params.repo, number: params.number }),
  });

  /** Comentários na linha ainda não enviados, por número de PR (só em memória). */
  private readonly drafts = signal<ReadonlyMap<number, readonly ReviewDraft[]>>(new Map());

  draftsOf(number: number): readonly ReviewDraft[] {
    return this.drafts().get(number) ?? [];
  }

  addDraft(number: number, draft: ReviewDraft): void {
    this.setDrafts(number, upsertDraft(this.draftsOf(number), draft));
  }

  removeDraft(number: number, draft: Pick<ReviewDraft, 'path' | 'side' | 'line'>): void {
    this.setDrafts(number, removeDraft(this.draftsOf(number), draftKey(draft)));
  }

  private setDrafts(number: number, list: readonly ReviewDraft[]): void {
    this.drafts.update((m) => new Map(m).set(number, list));
  }

  reload(): void {
    this.version.update((v) => v + 1);
  }

  private async act(action: (repo: number) => Promise<unknown>): Promise<boolean> {
    const repo = this.store.repo();
    if (!repo) return false;
    const ok = await this.store.run(async () => {
      await action(repo.id);
      return true;
    });
    if (ok) this.reload();
    return !!ok;
  }

  comment(number: number, body: string): Promise<boolean> {
    return this.act((repo) => this.ipc.call('forge_pull_comment', { repo, number, body }));
  }

  review(number: number, event: ReviewEvent, body = ''): Promise<boolean> {
    return this.act((repo) => this.ipc.call('forge_pull_review', { repo, number, event, body }));
  }

  /** Envia a revisão com todos os rascunhos do PR; só os limpa se o envio der certo. */
  async submitReview(
    number: number,
    headSha: string,
    event: ReviewEvent,
    body: string,
  ): Promise<boolean> {
    const comments = [...this.draftsOf(number)];
    const ok = await this.act((repo) =>
      this.ipc.call('forge_pull_review_submit', {
        repo,
        number,
        review: { head_sha: headSha, event, body, comments },
      }),
    );
    if (ok) this.setDrafts(number, []);
    return ok;
  }

  /** Responde a uma conversa; `commentId` é o comentário raiz. */
  reply(number: number, commentId: number, body: string): Promise<boolean> {
    return this.act((repo) => this.ipc.call('forge_pull_reply', { repo, number, commentId, body }));
  }

  resolve(threadId: string, resolved: boolean): Promise<boolean> {
    return this.act((repo) => this.ipc.call('forge_pull_resolve', { repo, threadId, resolved }));
  }

  merge(pr: PullRequest, method: MergeMethod, deleteBranch: boolean): Promise<boolean> {
    return this.act((repo) =>
      this.ipc.call('forge_pull_merge', {
        repo,
        number: pr.number,
        method,
        deleteBranch: deleteBranch && pr.same_repo ? pr.head : null,
      }),
    );
  }

  /** Liga o merge automático com `method`, ou desliga com `null`. */
  async setAutoMerge(pr: PullRequest, method: MergeMethod | null): Promise<boolean> {
    const ok = await this.act((repo) =>
      this.ipc.call('forge_pull_auto_merge', { repo, number: pr.number, method }),
    );
    // Se falhou (ex.: já estava no estado pedido), mostra o estado real.
    if (!ok) this.reload();
    return ok;
  }

  /**
   * Traz a branch do PR e troca para ela: do mesmo repositório, segue a
   * remota; de um fork, baixa para `pr-<número>`.
   */
  async checkout(pr: PullRequest): Promise<boolean> {
    const repo = this.store.repo();
    const remote = this.store.forge()?.remote;
    if (!repo || !remote) return false;
    if (pr.same_repo) {
      const fetched = await this.store.run(async () => {
        await this.ipc.call('fetch', { repo: repo.id });
        return true;
      });
      if (!fetched) return false;
      await this.store.reloadStatus();
      await this.store.switchBranch(`${remote}/${pr.head}`);
    } else {
      const ok = await this.store.run(async () => {
        await this.ipc.call('fetch_pull', { repo: repo.id, remote, number: pr.number });
        await this.ipc.call('checkout', { repo: repo.id, branch: `pr-${pr.number}` });
        return true;
      });
      if (!ok) return false;
    }
    this.store.view.set('history');
    return true;
  }

  async create(pull: NewPull): Promise<number | undefined> {
    const repo = this.store.repo();
    if (!repo) return undefined;
    const out = await this.store.run(() =>
      this.ipc.call('forge_pull_create', { repo: repo.id, pull }),
    );
    if (!out) return undefined;
    if (out.failed.length) {
      this.store.error.set(
        `PR #${out.pr.number} criado, mas não foi possível aplicar: ${out.failed.join(', ')}.`,
      );
    }
    this.state.set('open');
    this.toReview.set(false);
    this.selected.set(out.pr.number);
    this.reload();
    return out.pr.number;
  }
}
