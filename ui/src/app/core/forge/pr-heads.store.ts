import { DestroyRef, Injectable, effect, inject, signal, untracked } from '@angular/core';

import type { PrHead } from '../ipc/bindings/PrHead';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';
import { PENDING_POLL_MS, hasPending, headsBySha, refreshDelay } from './pr-heads';

/**
 * Selos de PR e CI do grafo: `head_sha` → PRs abertos com o estado do CI.
 * Carrega em segundo plano, só com conta conectada e o grafo na tela, e nunca
 * mostra erro (o selo é enfeite): em falha, fica o mapa anterior.
 */
@Injectable({ providedIn: 'root' })
export class PrHeadsStore {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  private readonly map = signal<ReadonlyMap<string, PrHead[]>>(new Map());
  /** Quantos grafos estão na tela (vê {@link attach}). */
  private readonly active = signal(0);
  private lastAt: number | undefined;
  private lastRepo: number | undefined;
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** Há uma consulta em andamento; outras esperam por ela. */
  private loading = false;
  /** Pediram carga durante a consulta: roda uma vez depois dela. */
  private dirty = false;

  readonly bySha = this.map.asReadonly();

  constructor() {
    // O que foi adiado com a janela escondida volta quando ela reaparece.
    const onVisible = () => {
      const repo = this.store.repo()?.id;
      if (!document.hidden && repo !== undefined && this.isOn()) this.schedule(repo);
    };
    document.addEventListener('visibilitychange', onVisible);
    inject(DestroyRef).onDestroy(() => {
      document.removeEventListener('visibilitychange', onVisible);
      clearTimeout(this.timer);
    });

    effect((onCleanup) => {
      const repo = this.store.repo()?.id;
      this.store.graphVersion();
      const on = this.isOn();
      untracked(() => {
        if (repo === undefined || !on) {
          this.map.set(new Map());
          this.lastAt = undefined;
          return;
        }
        if (repo !== this.lastRepo) this.map.set(new Map());
        this.schedule(repo);
      });
      onCleanup(() => clearTimeout(this.timer));
    });
  }

  /** O grafo entrou na tela; devolve a função para quando sair. */
  attach(): () => void {
    this.active.update((n) => n + 1);
    let done = false;
    return () => {
      if (done) return;
      done = true;
      this.active.update((n) => n - 1);
    };
  }

  private isOn(): boolean {
    return this.active() > 0 && !!this.store.forge() && !!this.store.account();
  }

  private schedule(repo: number): void {
    if (this.loading) {
      this.dirty = true;
      return;
    }
    clearTimeout(this.timer);
    const delay = refreshDelay({
      lastAt: this.lastAt,
      sameRepo: repo === this.lastRepo,
      now: Date.now(),
      hidden: typeof document !== 'undefined' && document.hidden,
    });
    if (delay === undefined) return;
    this.timer = setTimeout(() => void this.load(repo), delay);
  }

  private async load(repo: number): Promise<void> {
    this.loading = true;
    this.dirty = false;
    this.lastAt = Date.now();
    this.lastRepo = repo;
    let pending = false;
    try {
      const heads = await this.ipc.call('forge_pr_heads', { repo });
      if (this.store.repo()?.id === repo) {
        this.map.set(headsBySha(heads));
        pending = hasPending(heads);
      }
    } catch {
      // Sem rede, token vencido, limite da API: fica o que já estava.
    } finally {
      this.loading = false;
    }
    const current = this.store.repo()?.id;
    if (current === undefined || !this.isOn()) return;
    if (this.dirty || current !== repo) this.schedule(current);
    else if (pending) this.timer = setTimeout(() => this.schedule(repo), PENDING_POLL_MS);
  }
}
