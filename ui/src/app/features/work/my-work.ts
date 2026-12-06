import { ChangeDetectionStrategy, Component, computed, inject, resource } from '@angular/core';
import { openUrl } from '@tauri-apps/plugin-opener';

import { AccountsStore, GITHUB_HOST } from '../../core/forge/accounts.store';
import { IssuesStore } from '../../core/forge/issues.store';
import { PullsStore } from '../../core/forge/pulls.store';
import type { RefInfo } from '../../core/ipc/bindings/RefInfo';
import type { WorkItem } from '../../core/ipc/bindings/WorkItem';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { relativeDay } from '../../core/ui/format';
import { ProviderBadge } from '../../core/ui/provider';

/** Branches enviadas que ainda não têm PR aberto (exceto as principais). */
export function branchesWithoutPull(
  refs: readonly RefInfo[],
  pullHeads: readonly string[],
): RefInfo[] {
  const main = new Set(['main', 'master', 'develop', 'trunk']);
  const heads = new Set(pullHeads);
  return refs.filter(
    (r) =>
      r.kind === 'local' &&
      !!r.upstream &&
      !r.upstream_gone &&
      !main.has(r.name) &&
      !heads.has(r.name),
  );
}

/** O que precisa da pessoa em todos os repositórios da conta do GitHub. */
@Component({
  selector: 'app-my-work',
  templateUrl: './my-work.html',
  styleUrl: './my-work.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
})
export class MyWork {
  private readonly ipc = inject(IpcService);
  protected readonly store = inject(RepoStore);
  protected readonly accounts = inject(AccountsStore);
  private readonly pulls = inject(PullsStore);
  private readonly issues = inject(IssuesStore);

  protected readonly work = resource({
    params: () => (this.accounts.github() ? GITHUB_HOST : undefined),
    loader: ({ params }) => this.ipc.call('forge_my_work', { host: params }),
  });

  /** PRs abertos do repositório atual, para saber que branches já têm PR. */
  private readonly openPulls = resource({
    params: () => {
      const repo = this.store.repo();
      return repo && this.store.forge() && this.store.account() ? repo.id : undefined;
    },
    loader: ({ params }) => this.ipc.call('forge_pulls', { repo: params, prState: 'open' }),
  });

  /** `dono/nome` do repositório aberto. */
  private readonly here = computed(() => {
    const f = this.store.forge();
    return f ? `${f.owner}/${f.name}`.toLowerCase() : '';
  });

  protected readonly branches = computed(() =>
    this.openPulls.hasValue()
      ? branchesWithoutPull(
          this.store.status()?.refs ?? [],
          this.openPulls.value().map((p) => p.head),
        )
      : [],
  );

  protected when(iso: string): string {
    return relativeDay(Date.parse(iso));
  }

  protected isHere(item: WorkItem): boolean {
    return item.repo.toLowerCase() === this.here();
  }

  protected reload(): void {
    this.work.reload();
    this.openPulls.reload();
  }

  /** Abre no app quando é do repositório aberto; senão, no navegador. */
  protected open(item: WorkItem): void {
    if (this.isHere(item)) {
      if (item.is_pull) {
        this.pulls.state.set('open');
        this.pulls.toReview.set(false);
        this.pulls.selected.set(item.number);
        this.store.view.set('pulls');
      } else {
        this.issues.state.set('open');
        this.issues.mine.set(false);
        this.issues.filter.set({ text: '' });
        this.issues.selected.set(item.number);
        this.store.view.set('issues');
      }
    } else if (item.url.startsWith('https://')) {
      void openUrl(item.url);
    }
  }

  /** Troca para a branch (se preciso) e abre o formulário de PR. */
  protected async openPull(branch: RefInfo): Promise<void> {
    if (!branch.is_head) {
      await this.store.switchBranch(branch.name);
      if (this.store.currentBranch() !== branch.name) return;
    }
    this.store.view.set('new-pull');
  }
}
