import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  output,
  resource,
} from '@angular/core';

import type { Blame } from '../../core/ipc/bindings/Blame';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { relativeTime } from '../../core/ui/format';

export interface BlameRow {
  number: number;
  text: string;
  /** Presente só na primeira linha de cada trecho. */
  head?: { sha: string; summary: string; author: string; when: string; uncommitted: boolean };
  /** Trechos alternados, para separar visualmente. */
  odd: boolean;
  /** 0 (mais antigo) a 1 (mais novo) dentro do arquivo. */
  age: number;
}

/** Linhas da autoria prontas para a tabela. */
export function blameRows(blame: Blame, now = Date.now() / 1000): BlameRow[] {
  const times = blame.commits.map((c) => (c.uncommitted ? now : c.time));
  const oldest = Math.min(...times);
  const span = Math.max(1, Math.max(...times) - oldest);
  const rows: BlameRow[] = [];
  blame.hunks.forEach((h, i) => {
    const c = blame.commits[h.commit];
    const age = (times[h.commit] - oldest) / span;
    h.lines.forEach((text, j) => {
      rows.push({
        number: h.start + j,
        text,
        odd: i % 2 === 1,
        age,
        head:
          j === 0
            ? {
                sha: c.uncommitted ? '' : c.sha.slice(0, 7),
                summary: c.uncommitted ? 'Ainda não commitado' : c.summary,
                author: c.uncommitted ? 'Você' : c.author,
                when: c.uncommitted ? 'agora' : relativeTime(c.time, now),
                uncommitted: c.uncommitted,
              }
            : undefined,
      });
    });
  });
  return rows;
}

/**
 * Arquivo inteiro com a autoria de cada trecho (`authors`), ou só o conteúdo.
 * Sem `commit`, mostra a árvore de trabalho.
 */
@Component({
  selector: 'app-blame-view',
  templateUrl: './blame-view.html',
  styleUrl: './blame-view.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class BlameView {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  readonly path = input.required<string>();
  readonly commit = input<string>();
  readonly authors = input(true);
  /** Pediu para ver um commit da autoria. */
  readonly open = output<string>();

  private readonly blame = resource({
    params: () => {
      const repo = this.store.repo()?.id;
      if (repo === undefined) return undefined;
      // Sem commit, acompanha as mudanças na árvore de trabalho.
      if (!this.commit()) this.store.status();
      return { repo, path: this.path(), commit: this.commit() };
    },
    loader: ({ params }) => this.ipc.call('file_blame', params),
  });

  protected readonly loading = computed(() => this.blame.isLoading() && !this.blame.hasValue());
  protected readonly error = computed(() => !!this.blame.error());
  protected readonly truncated = computed(() => this.blame.value()?.truncated ?? false);
  protected readonly rows = computed(() =>
    this.blame.hasValue() ? blameRows(this.blame.value()) : [],
  );

  protected show(row: BlameRow): void {
    if (row.head?.sha && !row.head.uncommitted) {
      const full = this.blame.value()?.commits.find((c) => c.sha.startsWith(row.head!.sha));
      if (full) this.open.emit(full.sha);
    }
  }
}
