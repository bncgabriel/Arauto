import { Injectable, computed, inject, resource, signal } from '@angular/core';

import type { Issue } from '../ipc/bindings/Issue';
import type { IssueState } from '../ipc/bindings/IssueState';
import type { NewIssue } from '../ipc/bindings/NewIssue';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';

/** Filtros locais da lista (os de estado e responsável vão para a API). */
export interface IssueFilter {
  text: string;
  label?: string;
  milestone?: string;
}

/** Issue passa pelos filtros locais? */
export function matchesIssue(issue: Issue, f: IssueFilter): boolean {
  if (f.label && !issue.labels.some((l) => l.name === f.label)) return false;
  if (f.milestone && issue.milestone?.title !== f.milestone) return false;
  const q = f.text.trim().toLowerCase();
  if (!q) return true;
  const n = q.replace(/^#/, '');
  return (
    issue.title.toLowerCase().includes(q) ||
    String(issue.number) === n ||
    issue.author.toLowerCase().includes(q)
  );
}

/** Cor de label segura para o CSS (a API manda hex sem `#`). */
export function labelColor(hex: string): string {
  return /^[0-9a-f]{6}$/i.test(hex) ? `#${hex}` : '#8b95a5';
}

/** Issues do repositório aberto no GitHub. */
@Injectable({ providedIn: 'root' })
export class IssuesStore {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  readonly state = signal<IssueState>('open');
  readonly mine = signal(false);
  readonly filter = signal<IssueFilter>({ text: '' });
  readonly selected = signal<number | undefined>(undefined);
  /** Incrementado para recarregar sem mudar os filtros. */
  private readonly version = signal(0);

  /** Só com remoto no GitHub e conta conectada. */
  readonly ready = computed(() => !!this.store.forge() && !!this.store.account());

  readonly list = resource({
    params: () => {
      const repo = this.store.repo();
      const view = this.store.view();
      if (!repo || !this.ready() || (view !== 'issues' && view !== 'new-issue')) return undefined;
      return { repo: repo.id, issueState: this.state(), mine: this.mine(), v: this.version() };
    },
    loader: ({ params }) =>
      this.ipc.call('forge_issues', {
        repo: params.repo,
        issueState: params.issueState,
        mine: params.mine,
      }),
  });

  readonly options = resource({
    params: () => {
      const repo = this.store.repo();
      return repo && this.ready() && this.store.view() === 'new-issue' ? repo.id : undefined;
    },
    loader: ({ params }) => this.ipc.call('forge_issue_options', { repo: params }),
  });

  readonly shown = computed(() =>
    (this.list.value() ?? []).filter((i) => matchesIssue(i, this.filter())),
  );

  /** Labels e milestones que aparecem na lista, para os filtros. */
  readonly labels = computed(() =>
    [...new Set((this.list.value() ?? []).flatMap((i) => i.labels.map((l) => l.name)))].sort(),
  );
  readonly milestones = computed(() =>
    [
      ...new Set(
        (this.list.value() ?? []).flatMap((i) => (i.milestone ? [i.milestone.title] : [])),
      ),
    ].sort(),
  );

  readonly current = computed(() => {
    const list = this.shown();
    const n = this.selected();
    return list.find((i) => i.number === n) ?? list[0];
  });

  reload(): void {
    this.version.update((v) => v + 1);
  }

  /** Troca uma issue da lista pela versão nova vinda da API. */
  private replace(issue: Issue): void {
    this.list.update((list) => list?.map((i) => (i.number === issue.number ? issue : i)));
  }

  async assignToMe(number: number): Promise<boolean> {
    const repo = this.store.repo();
    if (!repo) return false;
    const issue = await this.store.run(() =>
      this.ipc.call('forge_issue_assign', { repo: repo.id, number }),
    );
    if (issue) this.replace(issue);
    return !!issue;
  }

  async create(issue: NewIssue): Promise<Issue | undefined> {
    const repo = this.store.repo();
    if (!repo) return undefined;
    const created = await this.store.run(() =>
      this.ipc.call('forge_issue_create', { repo: repo.id, issue }),
    );
    if (created) {
      this.state.set('open');
      this.selected.set(created.number);
      this.reload();
    }
    return created;
  }

  /** Cria a branch da issue (e troca para ela). */
  async startBranch(name: string, start: string): Promise<boolean> {
    const repo = this.store.repo();
    if (!repo) return false;
    const ok = await this.store.run(async () => {
      await this.ipc.call('create_branch', { repo: repo.id, name, start, switch: true });
      return true;
    });
    return !!ok;
  }
}
