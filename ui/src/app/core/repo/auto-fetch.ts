import { Injectable, effect, inject, untracked } from '@angular/core';

import { IpcService } from '../ipc/ipc.service';
import { JobsStore } from '../jobs/jobs.store';
import { SettingsStore } from '../settings/settings.store';
import { RepoStore } from './repo.store';

/**
 * Fetch periódico do repositório aberto, conforme as configurações. Pula a vez
 * se o app estiver ocupado ou já houver um job no repositório; erros (sem
 * rede, sem login) ficam em silêncio, e o fetch manual continua mostrando.
 */
@Injectable({ providedIn: 'root' })
export class AutoFetch {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);
  private readonly settings = inject(SettingsStore);
  private readonly jobs = inject(JobsStore);

  constructor() {
    if (!this.ipc.available) return;
    effect((onCleanup) => {
      const s = this.settings.value();
      const repo = this.store.repo()?.id;
      if (!s.autoFetch || repo === undefined) return;
      const timer = setInterval(
        () => untracked(() => void this.tick(repo, s.prune)),
        s.fetchMinutes * 60_000,
      );
      onCleanup(() => clearInterval(timer));
    });
  }

  private async tick(repo: number, prune: boolean): Promise<void> {
    if (this.store.repo()?.id !== repo || this.store.busy()) return;
    const path = this.store.repo()?.path;
    if (this.jobs.active().some((j) => j.repo === path)) return;
    try {
      await this.ipc.call('fetch', { repo, prune });
    } catch {
      // Sem rede ou sem login: tenta de novo na próxima vez.
    }
  }
}
