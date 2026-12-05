import { DestroyRef, Injectable, computed, inject, signal } from '@angular/core';

import type { AppError } from '../ipc/bindings/AppError';
import type { JobEvent } from '../ipc/bindings/JobEvent';
import type { JobKind } from '../ipc/bindings/JobKind';
import { IpcService } from '../ipc/ipc.service';

export type JobStatus = 'queued' | 'running' | 'done' | 'failed' | 'cancelled';

export interface Job {
  id: number;
  repo: string;
  label: string;
  kind: JobKind;
  status: JobStatus;
  message?: string;
  percent?: number | null;
  error?: AppError;
}

/** Estado da fila de operações, alimentado pelos eventos `job://event`. */
@Injectable({ providedIn: 'root' })
export class JobsStore {
  private readonly ipc = inject(IpcService);
  private readonly jobs = signal<ReadonlyMap<number, Job>>(new Map());

  readonly all = computed(() => [...this.jobs().values()]);
  readonly active = computed(() =>
    this.all().filter((j) => j.status === 'queued' || j.status === 'running'),
  );

  constructor() {
    if (!this.ipc.available) return;
    const unlisten = this.ipc.on('job://event', (ev) => this.apply(ev));
    inject(DestroyRef).onDestroy(() => void unlisten.then((fn) => fn()));
  }

  apply(ev: JobEvent): void {
    this.jobs.update((current) => {
      const next = new Map(current);
      if (ev.type === 'queued') {
        next.set(ev.id, {
          id: ev.id,
          repo: ev.repo,
          label: ev.label,
          kind: ev.kind,
          status: 'queued',
        });
        return next;
      }
      const job = next.get(ev.id);
      if (!job) return current;
      switch (ev.type) {
        case 'started':
          next.set(ev.id, { ...job, status: 'running' });
          break;
        case 'progress':
          next.set(ev.id, { ...job, message: ev.message, percent: ev.percent });
          break;
        case 'done':
          next.set(ev.id, { ...job, status: 'done' });
          break;
        case 'failed':
          next.set(ev.id, { ...job, status: 'failed', error: ev.error });
          break;
        case 'cancelled':
          next.set(ev.id, { ...job, status: 'cancelled' });
          break;
      }
      return next;
    });
  }
}
