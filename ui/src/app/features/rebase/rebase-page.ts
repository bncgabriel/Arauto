import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  linkedSignal,
  resource,
  signal,
} from '@angular/core';

import type { PlanCommit } from '../../core/ipc/bindings/PlanCommit';
import type { RebaseAction } from '../../core/ipc/bindings/RebaseAction';
import { IpcService } from '../../core/ipc/ipc.service';
import { defaultStart } from '../../core/repo/branch-name';
import { RepoStore } from '../../core/repo/repo.store';

export interface RebaseRow extends PlanCommit {
  action: RebaseAction;
  /** Mensagem nova (reword). */
  message: string;
}

export const ACTIONS: { value: RebaseAction; label: string }[] = [
  { value: 'pick', label: 'Manter' },
  { value: 'reword', label: 'Editar mensagem' },
  { value: 'squash', label: 'Juntar ao anterior' },
  { value: 'fixup', label: 'Juntar, sem a mensagem' },
  { value: 'edit', label: 'Pausar para editar' },
  { value: 'drop', label: 'Remover' },
];

/**
 * Como a branch fica depois do rebase (do mais antigo ao mais novo), quantos
 * commits cada um absorve e o primeiro problema que impede começar.
 */
export function rebasePreview(rows: readonly RebaseRow[]): {
  commits: { summary: string; joined: number; paused: boolean }[];
  error?: string;
} {
  const commits: { summary: string; joined: number; paused: boolean }[] = [];
  for (const r of rows) {
    switch (r.action) {
      case 'drop':
        break;
      case 'squash':
      case 'fixup': {
        const last = commits.at(-1);
        if (!last) {
          return {
            commits,
            error: `"${r.summary}" não tem um commit acima para se juntar.`,
          };
        }
        last.joined++;
        break;
      }
      case 'reword':
        if (!r.message.trim()) {
          return { commits, error: `Escreva a mensagem nova de ${r.sha.slice(0, 7)}.` };
        }
        commits.push({ summary: r.message.trim().split('\n')[0], joined: 0, paused: false });
        break;
      default:
        commits.push({ summary: r.summary, joined: 0, paused: r.action === 'edit' });
    }
  }
  return { commits };
}

/** Rebase interativo: reordenar, juntar, editar mensagens e remover commits. */
@Component({
  selector: 'app-rebase-page',
  templateUrl: './rebase-page.html',
  styleUrl: './rebase-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class RebasePage {
  private readonly ipc = inject(IpcService);
  protected readonly store = inject(RepoStore);

  protected readonly actions = ACTIONS;

  private readonly refs = computed(() => this.store.status()?.refs ?? []);
  protected readonly onto = linkedSignal(
    () => this.store.rebaseOnto() ?? defaultStart(this.refs(), this.store.forge()?.remote),
  );
  protected readonly bases = computed(() => {
    const names = this.refs()
      .filter((r) => r.kind !== 'tag' && !r.is_head && !r.name.endsWith('/HEAD'))
      .map((r) => r.name);
    return names.includes(this.onto()) ? names : [this.onto(), ...names];
  });

  protected readonly plan = resource({
    params: () => {
      const repo = this.store.repo();
      return repo ? { repo: repo.id, onto: this.onto() } : undefined;
    },
    loader: ({ params }) => this.ipc.call('rebase_plan', params),
  });

  protected readonly rows = linkedSignal<PlanCommit[] | undefined, RebaseRow[]>({
    source: () => (this.plan.hasValue() ? this.plan.value() : undefined),
    computation: (plan) => (plan ?? []).map((c) => ({ ...c, action: 'pick', message: c.summary })),
  });

  protected readonly preview = computed(() => rebasePreview(this.rows()));
  protected readonly published = computed(() => !!this.store.status()?.working.upstream);
  protected readonly unchanged = computed(() =>
    this.rows().every((r, i) => r.action === 'pick' && r.sha === this.plan.value()?.[i]?.sha),
  );

  protected readonly dragging = signal<number | undefined>(undefined);

  protected setAction(i: number, action: RebaseAction): void {
    this.rows.update((rows) => rows.map((r, j) => (j === i ? { ...r, action } : r)));
  }

  protected setMessage(i: number, message: string): void {
    this.rows.update((rows) => rows.map((r, j) => (j === i ? { ...r, message } : r)));
  }

  protected move(from: number, to: number): void {
    if (to < 0 || to >= this.rows().length || from === to) return;
    this.rows.update((rows) => {
      const next = [...rows];
      const [item] = next.splice(from, 1);
      next.splice(to, 0, item);
      return next;
    });
  }

  protected dragStart(event: DragEvent, i: number): void {
    this.dragging.set(i);
    event.dataTransfer?.setData('text/plain', String(i));
    if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move';
  }

  protected dragOver(event: DragEvent): void {
    if (this.dragging() !== undefined) event.preventDefault();
  }

  protected drop(event: DragEvent, to: number): void {
    event.preventDefault();
    const from = this.dragging();
    this.dragging.set(undefined);
    if (from !== undefined) this.move(from, to);
  }

  protected cancel(): void {
    this.store.view.set('history');
  }

  protected async start(): Promise<void> {
    const repo = this.store.repo();
    if (!repo || this.preview().error || this.unchanged()) return;
    const steps = this.rows().map((r) => ({
      sha: r.sha,
      action: r.action,
      message: r.action === 'reword' ? r.message : undefined,
    }));
    await this.store.run(() =>
      this.ipc.call('rebase_interactive', { repo: repo.id, onto: this.onto(), steps }),
    );
    await this.store.reloadStatus();
    const conflicted = (this.store.status()?.working.files ?? []).some((f) => f.conflicted);
    this.store.view.set(conflicted ? 'conflicts' : 'history');
  }
}
