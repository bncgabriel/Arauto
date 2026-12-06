import { Injectable, computed, inject, resource } from '@angular/core';

import type { FileDiff } from '../ipc/bindings/FileDiff';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from './repo.store';

/** Linhas adicionadas e removidas de um diff. */
export function lineCounts(diff: FileDiff): { additions: number; deletions: number } {
  let additions = 0;
  let deletions = 0;
  for (const h of diff.hunks) {
    for (const l of h.lines) {
      if (l.kind === 'add') additions++;
      else if (l.kind === 'del') deletions++;
    }
  }
  return { additions, deletions };
}

/**
 * Dados do commit selecionado (detalhes e diff por arquivo), carregados uma vez
 * e usados pelo painel de detalhes e pelo diff embaixo do grafo.
 */
@Injectable({ providedIn: 'root' })
export class CommitData {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  // Comparado por valor: o resumo do repositório é trocado a cada atualização
  // do grafo, e isso não pode recarregar (e esvaziar) o mesmo commit.
  private readonly params = computed(
    () => {
      const repo = this.store.repo();
      const commit = this.store.selectedCommit();
      return repo && commit ? { repo: repo.id, commit } : undefined;
    },
    { equal: (a, b) => a?.repo === b?.repo && a?.commit === b?.commit },
  );

  readonly details = resource({
    params: () => this.params(),
    loader: ({ params }) => this.ipc.call('commit_details', params),
  });

  readonly files = resource({
    params: () => this.params(),
    loader: async ({ params }) => {
      const files = await this.ipc.call('commit_diff', params);
      if (this.store.selectedCommit() === params.commit) {
        // Mantém o arquivo aberto se o commit novo também mexeu nele.
        const current = this.store.selectedCommitFile();
        this.store.selectedCommitFile.set(
          files.some((f) => f.path === current) ? current : files[0]?.path,
        );
      }
      return files.map((diff) => ({ diff, ...lineCounts(diff) }));
    },
  });

  readonly totals = computed(() => {
    const list = this.files.value() ?? [];
    return {
      additions: list.reduce((n, f) => n + f.additions, 0),
      deletions: list.reduce((n, f) => n + f.deletions, 0),
    };
  });

  readonly selectedDiff = computed(() => {
    const path = this.store.selectedCommitFile();
    return this.files.value()?.find((f) => f.diff.path === path)?.diff;
  });
}
