import { computed, inject, Injectable, signal } from '@angular/core';
import { isTauri } from '@tauri-apps/api/core';

import { type AskpassRequest } from '../../core/ipc/bindings/AskpassRequest';
import { IpcService } from '../../core/ipc/ipc.service';

@Injectable({ providedIn: 'root' })
export class AskpassService {
  private readonly ipc = inject(IpcService);
  private readonly queue = signal<AskpassRequest[]>([]);

  readonly current = computed(() => this.queue()[0] ?? null);

  constructor() {
    if (isTauri()) {
      void this.ipc.on('askpass://request', (req) => this.enqueue(req));
      void this.ipc.on('askpass://close', (id) => this.close(id));
    }
  }

  enqueue(req: AskpassRequest): void {
    this.queue.update((list) => [...list, req]);
  }

  close(id: number): void {
    this.queue.update((list) => list.filter((item) => item.id !== id));
  }

  async reply(answer: string | null): Promise<void> {
    const req = this.current();
    if (!req) return;
    this.close(req.id);
    await this.ipc.call('askpass_reply', { id: req.id, answer });
  }
}
