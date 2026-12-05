import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  resource,
  signal,
} from '@angular/core';

import type { RepoSummary } from './core/ipc/bindings/RepoSummary';
import { IpcError, IpcService } from './core/ipc/ipc.service';
import { JobsStore } from './core/jobs/jobs.store';
import { GraphView } from './features/graph/graph-view';

@Component({
  selector: 'app-root',
  imports: [GraphView],
  templateUrl: './app.html',
  styleUrl: './app.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class App {
  private readonly ipc = inject(IpcService);
  private readonly jobs = inject(JobsStore);

  protected readonly inTauri = this.ipc.available;
  protected readonly info = resource({
    loader: () => (this.inTauri ? this.ipc.call('app_info') : Promise.resolve(undefined)),
  });

  protected readonly path = signal('');
  protected readonly repo = signal<RepoSummary | undefined>(undefined);
  protected readonly opening = signal(false);
  protected readonly openError = signal<string | undefined>(undefined);
  /** Mensagem de progresso da operação em andamento, se houver. */
  protected readonly progress = computed(() => this.jobs.active().find((j) => j.message)?.message);

  protected async open(event: Event): Promise<void> {
    event.preventDefault();
    const path = this.path().trim();
    if (!path || this.opening()) return;
    this.opening.set(true);
    this.openError.set(undefined);
    try {
      const previous = this.repo();
      const opened = await this.ipc.call('repo_open', { path });
      this.repo.set(opened);
      if (previous) void this.ipc.call('repo_close', { repo: previous.id });
    } catch (e) {
      this.openError.set(e instanceof IpcError ? e.message : String(e));
    } finally {
      this.opening.set(false);
    }
  }
}
