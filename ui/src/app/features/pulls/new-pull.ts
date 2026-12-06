import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  linkedSignal,
  resource,
  signal,
} from '@angular/core';

import { labelColor } from '../../core/forge/issues.store';
import { PullsStore } from '../../core/forge/pulls.store';
import { IpcService } from '../../core/ipc/ipc.service';
import { defaultStart } from '../../core/repo/branch-name';
import { RepoStore } from '../../core/repo/repo.store';
import { ProviderBadge, githubKind } from '../../core/ui/provider';

/** Título sugerido a partir do nome da branch (`feature/ARAUTO-31-x` → `ARAUTO-31 x`). */
export function titleFromBranch(branch: string): string {
  const last = branch.slice(branch.lastIndexOf('/') + 1);
  const text = last.replace(/[-_]+/g, ' ').trim();
  const key = /^([A-Z][A-Z0-9]*) (\d+)\b/.exec(text);
  const out = key ? `${key[1]}-${key[2]}${text.slice(key[0].length)}` : text;
  return out.charAt(0).toUpperCase() + out.slice(1);
}

/** Cria um pull request da branch atual no GitHub. */
@Component({
  selector: 'app-new-pull',
  templateUrl: './new-pull.html',
  styleUrl: './new-pull.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
})
export class NewPull {
  private readonly ipc = inject(IpcService);
  protected readonly store = inject(RepoStore);
  protected readonly pulls = inject(PullsStore);

  protected readonly githubKind = githubKind;
  protected readonly color = labelColor;

  protected readonly head = computed(() => this.store.currentBranch());
  private readonly remote = computed(() => this.store.forge()?.remote ?? 'origin');

  /** Branches do remoto, sem o prefixo (`main`, `develop`…). */
  protected readonly bases = computed(() => {
    const prefix = `${this.remote()}/`;
    return (this.store.status()?.refs ?? [])
      .filter((r) => r.kind === 'remote' && r.name.startsWith(prefix) && !r.name.endsWith('/HEAD'))
      .map((r) => r.name.slice(prefix.length))
      .filter((b) => b !== this.head());
  });

  protected readonly base = linkedSignal(() => {
    const start = defaultStart(this.store.status()?.refs ?? [], this.remote());
    const prefix = `${this.remote()}/`;
    return start.startsWith(prefix) ? start.slice(prefix.length) : (this.bases()[0] ?? 'main');
  });

  /** A branch está no remoto e sem commits por enviar? */
  protected readonly published = computed(() => {
    const w = this.store.status()?.working;
    return !!w?.upstream && w.ahead === 0;
  });

  protected readonly options = resource({
    params: () => {
      const repo = this.store.repo();
      return repo && this.pulls.ready() ? repo.id : undefined;
    },
    loader: ({ params }) => this.ipc.call('forge_pull_options', { repo: params }),
  });

  protected readonly compare = resource({
    params: () => {
      const repo = this.store.repo();
      const head = this.head();
      // Só depois do push: a comparação é feita no provedor.
      if (!repo || !head || !this.store.status()?.working.upstream) return undefined;
      return { repo: repo.id, base: this.base(), head };
    },
    loader: ({ params }) => this.ipc.call('forge_pull_compare', params),
  });

  protected readonly title = linkedSignal(() => {
    const commits = this.compare.value()?.commits ?? [];
    if (commits.length === 1) return commits[0].summary;
    return titleFromBranch(this.head() ?? '');
  });
  protected readonly body = linkedSignal(() => this.options.value()?.template ?? '');
  protected readonly draft = signal(false);
  protected readonly assignMe = signal(true);
  protected readonly labels = signal<string[]>([]);
  protected readonly reviewers = signal<string[]>([]);
  protected readonly milestone = signal<number | undefined>(undefined);

  protected readonly people = computed(() => {
    const me = this.store.account()?.login;
    return (this.options.value()?.people ?? []).filter((p) => p !== me);
  });

  protected readonly canCreate = computed(
    () =>
      !!this.head() &&
      this.published() &&
      !!this.title().trim() &&
      (this.compare.value()?.ahead_by ?? 1) > 0 &&
      !this.store.busy(),
  );

  protected toggle(list: 'labels' | 'reviewers', name: string): void {
    this[list].update((l) => (l.includes(name) ? l.filter((x) => x !== name) : [...l, name]));
  }

  protected setMilestone(value: string): void {
    this.milestone.set(value ? Number(value) : undefined);
  }

  /** Envia a branch (com upstream, se ainda não tiver). */
  protected async push(): Promise<void> {
    const repo = this.store.repo();
    if (!repo) return;
    await this.store.run(() => this.ipc.call('push', { repo: repo.id, forceWithLease: false }));
    await this.store.reloadStatus();
  }

  protected async submit(): Promise<void> {
    const head = this.head();
    const me = this.store.account()?.login;
    if (!head || !this.canCreate()) return;
    const number = await this.pulls.create({
      title: this.title().trim(),
      body: this.body(),
      head,
      base: this.base(),
      draft: this.draft(),
      labels: this.labels(),
      assignees: this.assignMe() && me ? [me] : [],
      reviewers: this.reviewers(),
      milestone: this.milestone(),
    });
    if (number !== undefined) this.store.view.set('pulls');
  }
}
