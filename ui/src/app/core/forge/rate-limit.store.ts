import { DestroyRef, Injectable, computed, inject, signal } from '@angular/core';

import type { RateLimit } from '../ipc/bindings/RateLimit';
import { IpcService } from '../ipc/ipc.service';
import { rateLimitMessage } from './rate-limit';

/**
 * Limite de requisições da API atingido, alimentado por `forge://rate-limit`.
 * Fica só o instante mais distante (várias chamadas em paralelo mandam um
 * evento cada) e some sozinho quando o instante passa.
 */
@Injectable({ providedIn: 'root' })
export class RateLimitStore {
  private readonly ipc = inject(IpcService);
  private readonly resetAt = signal<number | undefined>(undefined);
  private timer: ReturnType<typeof setTimeout> | undefined;

  /** O aviso para a barra de status, ou `undefined` sem limite ativo. */
  readonly message = computed(() => rateLimitMessage(this.resetAt()));

  constructor() {
    const destroy = inject(DestroyRef);
    destroy.onDestroy(() => clearTimeout(this.timer));
    if (!this.ipc.available) return;
    const unlisten = this.ipc.on('forge://rate-limit', (ev) => this.apply(ev));
    destroy.onDestroy(() => void unlisten.then((fn) => fn()));
  }

  apply(ev: RateLimit): void {
    const current = this.resetAt();
    if (current !== undefined && ev.reset_at <= current && current * 1000 > Date.now()) return;
    this.resetAt.set(ev.reset_at);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.resetAt.set(undefined), ev.reset_at * 1000 - Date.now());
  }
}
