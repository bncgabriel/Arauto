import { Injectable, computed, inject, signal } from '@angular/core';

import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from './repo.store';
import { isRestricted } from './trust';

/** Repositórios confiáveis e o modo restrito do repositório aberto. */
@Injectable({ providedIn: 'root' })
export class TrustStore {
  private readonly ipc = inject(IpcService);
  private readonly repos = inject(RepoStore);

  readonly list = signal<string[]>([]);
  readonly restricted = computed(() => isRestricted(this.repos.repo()));

  async load(): Promise<void> {
    try {
      this.list.set(await this.ipc.call('trusted_repos'));
    } catch {
      // Fora do Tauri ou sem a lista: fica vazia.
    }
  }

  async trust(path: string): Promise<void> {
    await this.repos.run(() => this.ipc.call('trust_repo', { path }));
    await this.afterChange();
  }

  async untrust(path: string): Promise<void> {
    await this.repos.run(() => this.ipc.call('untrust_repo', { path }));
    await this.afterChange();
  }

  /** O núcleo diz se o repositório aberto continua confiável (o texto do caminho pode diferir). */
  private async afterChange(): Promise<void> {
    const open = this.repos.repo();
    if (open) {
      const trusted = await this.ipc.call('is_trusted', { path: open.path });
      this.repos.repo.update((r) => (r && r.id === open.id ? { ...r, trusted } : r));
    }
    await this.load();
  }
}
