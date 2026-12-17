import { Injectable, effect, inject, signal, untracked } from '@angular/core';

import { IpcService } from '../../core/ipc/ipc.service';
import { RemoteCheck, remoteChecks, warningFiles } from '../../core/repo/merge-preview';
import { RepoStore } from '../../core/repo/repo.store';

/**
 * Branches locais cujo merge com o upstream vai conflitar. Calculado em
 * segundo plano, uma branch por vez, sempre que as refs mudam (fetch manual
 * ou automático), e só para quem mudou. Erro ou git antigo: sem aviso.
 */
@Injectable({ providedIn: 'root' })
export class RemoteConflicts {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  /** Nome da branch local → arquivos em conflito. */
  readonly files = signal<Record<string, string[]>>({});

  private cache = new Map<string, { key: string; files: string[] }>();
  private cachedRepo: number | undefined;
  private run = 0;

  constructor() {
    if (!this.ipc.available) return;
    effect(() => {
      const repo = this.store.repo()?.id;
      const refs = this.store.status()?.refs ?? [];
      untracked(() => void this.update(repo, remoteChecks(refs)));
    });
  }

  private async update(repo: number | undefined, checks: RemoteCheck[]): Promise<void> {
    const run = ++this.run;
    if (repo !== this.cachedRepo) {
      this.cache = new Map();
      this.cachedRepo = repo;
    }
    const names = new Set(checks.map((c) => c.branch));
    for (const name of this.cache.keys()) if (!names.has(name)) this.cache.delete(name);
    this.publish(checks);
    if (repo === undefined) return;
    for (const c of checks) {
      if (this.cache.get(c.branch)?.key === c.key) continue;
      let files: string[] = [];
      try {
        files = warningFiles(
          await this.ipc.call('merge_preview', { repo, ours: c.branch, theirs: c.upstream }),
        );
      } catch {
        // Sem previsão: sem aviso.
      }
      // A chave identifica o par de commits: o resultado vale mesmo se a rodada ficou velha.
      if (this.cachedRepo !== repo) return;
      this.cache.set(c.branch, { key: c.key, files });
      if (run !== this.run) return;
      this.publish(checks);
    }
  }

  private publish(checks: RemoteCheck[]): void {
    const out: Record<string, string[]> = {};
    for (const c of checks) {
      const hit = this.cache.get(c.branch);
      if (hit?.key === c.key && hit.files.length) out[c.branch] = hit.files;
    }
    this.files.set(out);
  }
}
