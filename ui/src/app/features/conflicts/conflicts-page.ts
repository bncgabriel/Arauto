import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  linkedSignal,
  resource,
  signal,
} from '@angular/core';

import type { PendingOp } from '../../core/ipc/bindings/PendingOp';
import { IpcService } from '../../core/ipc/ipc.service';
import {
  type ConflictChunk,
  type Resolution,
  composeResolved,
  parseConflicts,
  resolvedLines,
} from '../../core/repo/conflicts';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';

type Conflict = Extract<ConflictChunk, { kind: 'conflict' }>;

const OP_LABEL: Record<PendingOp, string> = {
  merge: 'Merge',
  rebase: 'Rebase',
  cherry_pick: 'Cherry-pick',
  revert: 'Revert',
  bisect: 'Bisect',
};

/** Resolve conflitos de merge, rebase, cherry-pick e revert, um trecho por vez. */
@Component({
  selector: 'app-conflicts-page',
  templateUrl: './conflicts-page.html',
  styleUrl: './conflicts-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ConflictsPage {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);

  protected readonly files = computed(() =>
    (this.store.status()?.working.files ?? []).filter((f) => f.conflicted).map((f) => f.path),
  );
  /** Resolvidos nesta tela, para mostrar com ✓ depois que saem da lista de conflitos. */
  protected readonly resolved = signal<string[]>([]);

  protected readonly path = linkedSignal(() => {
    const wanted = this.store.conflictPath();
    const files = this.files();
    return wanted && files.includes(wanted) ? wanted : files[0];
  });

  private readonly content = resource({
    params: () => {
      const repo = this.store.repo();
      const path = this.path();
      return repo && path ? { repo: repo.id, path } : undefined;
    },
    loader: ({ params }) => this.ipc.call('conflict_file', params),
  });

  protected readonly loading = computed(() => this.content.isLoading());
  protected readonly error = computed(() => this.content.error());

  protected readonly parsed = computed(() =>
    this.content.hasValue() ? parseConflicts(this.content.value()) : undefined,
  );
  protected readonly conflicts = computed(
    () => (this.parsed()?.chunks.filter((c) => c.kind === 'conflict') ?? []) as Conflict[],
  );

  protected readonly index = linkedSignal({
    source: () => this.path(),
    computation: () => 0,
  });
  protected readonly resolutions = linkedSignal<string | undefined, Map<number, Resolution>>({
    source: () => this.path(),
    computation: () => new Map(),
  });

  protected readonly current = computed(() => this.conflicts()[this.index()]);
  protected readonly currentResolution = computed(() => this.resolutions().get(this.index()));
  protected readonly resultText = computed(() => {
    const c = this.current();
    const r = this.currentResolution();
    return c && r ? resolvedLines(c, r).join('\n') : '';
  });

  protected readonly pending = computed(() => this.store.status()?.pending ?? undefined);
  protected readonly opLabel = computed(() => {
    const op = this.pending();
    return op ? OP_LABEL[op] : 'Operação';
  });

  /** Arquivo pronto para gravar: todos os trechos resolvidos. */
  protected readonly final = computed(() => {
    const p = this.parsed();
    return p ? composeResolved(p, this.resolutions()) : undefined;
  });
  protected readonly doneCount = computed(() => this.resolutions().size);

  protected pick(path: string): void {
    this.store.conflictPath.set(path);
    this.path.set(path);
  }

  protected resolve(choice: 'ours' | 'theirs' | 'both'): void {
    this.set(this.index(), { choice });
    this.next();
  }

  protected resolveAll(choice: 'ours' | 'theirs'): void {
    const all = new Map<number, Resolution>();
    this.conflicts().forEach((_, i) => all.set(i, { choice }));
    this.resolutions.set(all);
  }

  protected edit(text: string): void {
    this.set(this.index(), { choice: 'custom', text });
  }

  private set(i: number, r: Resolution): void {
    this.resolutions.update((m) => new Map(m).set(i, r));
  }

  protected prev(): void {
    this.index.update((i) => Math.max(0, i - 1));
  }

  protected next(): void {
    this.index.update((i) => Math.min(this.conflicts().length - 1, i + 1));
  }

  protected async markResolved(): Promise<void> {
    const repo = this.store.repo();
    const path = this.path();
    const content = this.final();
    if (!repo || !path || content === undefined) return;
    const ok = await this.store.run(async () => {
      await this.ipc.call('resolve_conflict', { repo: repo.id, path, content });
      return true;
    });
    if (!ok) return;
    this.resolved.update((r) => [...r, path]);
    this.store.conflictPath.set(undefined);
    await this.store.reloadStatus();
  }

  protected async finish(abort: boolean): Promise<void> {
    const repo = this.store.repo();
    const op = this.pending();
    if (!repo || !op) return;
    if (
      abort &&
      !(await this.dialogs.confirm(
        `Abortar ${this.opLabel().toLowerCase()}?`,
        'O repositório volta ao estado de antes da operação. As resoluções feitas aqui se perdem.',
        'Abortar',
        true,
      ))
    ) {
      return;
    }
    const ok = await this.store.run(async () => {
      await this.ipc.call('resolve_pending', { repo: repo.id, op, abort });
      return true;
    });
    if (ok) {
      await this.store.reloadStatus();
      if (!this.files().length) this.store.view.set('history');
    }
  }

  protected close(): void {
    this.store.view.set('history');
  }
}
