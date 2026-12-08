import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  afterRenderEffect,
  computed,
  inject,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { openUrl } from '@tauri-apps/plugin-opener';

import {
  PipelinesStore,
  type RunFilter,
  type RunState,
  averageDuration,
  duration,
  elapsed,
  isActive,
  stages,
  stateOf,
} from '../../core/forge/pipelines.store';
import type { PipelineJob } from '../../core/ipc/bindings/PipelineJob';
import type { PipelineRun } from '../../core/ipc/bindings/PipelineRun';
import { RepoStore } from '../../core/repo/repo.store';
import { relativeTime } from '../../core/ui/format';

const STATE_LABEL: Record<RunState, string> = {
  success: 'Passou',
  failure: 'Falhou',
  cancelled: 'Cancelado',
  running: 'Rodando',
  queued: 'Na fila',
  skipped: 'Pulado',
};

/** Execuções de CI (GitHub Actions): lista, jobs por etapa e log. */
@Component({
  selector: 'app-pipelines-page',
  templateUrl: './pipelines-page.html',
  styleUrl: './pipelines-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PipelinesPage {
  protected readonly store = inject(RepoStore);
  protected readonly ci = inject(PipelinesStore);

  readonly connect = output();

  protected readonly stateOf = stateOf;
  protected readonly isActive = isActive;
  protected readonly label = STATE_LABEL;
  protected readonly filters: [RunFilter, string][] = [
    ['all', 'Todas'],
    ['running', 'Rodando'],
    ['failed', 'Falharam'],
    ['mine', 'Minhas'],
  ];

  /** Relógio para as durações ao vivo. */
  protected readonly now = signal(Date.now());
  protected readonly follow = signal(true);
  private readonly logBox = viewChild<ElementRef<HTMLElement>>('logBox');

  protected readonly stages = computed(() =>
    stages(this.ci.jobs.hasValue() ? this.ci.jobs.value() : []),
  );

  protected readonly progress = computed(() => {
    const jobs = this.ci.jobs.hasValue() ? this.ci.jobs.value() : [];
    const done = jobs.filter((j) => !isActive(j.status)).length;
    return { done, total: jobs.length };
  });

  /** Previsão do fim pela média das últimas execuções do mesmo workflow. */
  protected readonly eta = computed(() => {
    const run = this.ci.current();
    if (!run || !isActive(run.status) || !this.ci.list.hasValue()) return undefined;
    const avg = averageDuration(this.ci.list.value(), run.workflow);
    if (avg === undefined) return undefined;
    const left = avg - elapsed(run.started_at, undefined, this.now());
    return left > 60
      ? `mais ${Math.round(left / 60)} min`
      : left > 0
        ? 'menos de 1 min'
        : 'a qualquer momento';
  });

  constructor() {
    const timer = setInterval(() => {
      if (this.ci.runningCount()) this.now.set(Date.now());
    }, 1000);
    inject(DestroyRef).onDestroy(() => clearInterval(timer));

    // Log novo: rola até o fim, se "Rolar junto" estiver marcado.
    afterRenderEffect(() => {
      this.ci.log.value();
      const box = this.logBox()?.nativeElement;
      if (box && this.follow()) box.scrollTop = box.scrollHeight;
    });
  }

  protected runTime(run: PipelineRun): string {
    if (!run.started_at) return '';
    const end = isActive(run.status) ? undefined : run.updated_at;
    return duration(elapsed(run.started_at, end, this.now()));
  }

  protected jobTime(job: PipelineJob): string {
    if (job.status === 'queued' || job.status === 'waiting') return 'na fila';
    if (!job.started_at) return '';
    return duration(elapsed(job.started_at, job.completed_at, this.now()));
  }

  protected when(run: PipelineRun): string {
    return relativeTime(Date.parse(run.updated_at) / 1000, this.now() / 1000);
  }

  protected countOf(filter: RunFilter): number | undefined {
    if (filter === 'running') return this.ci.runningCount() || undefined;
    if (filter === 'failed') return this.ci.failedCount() || undefined;
    return undefined;
  }

  protected source(run: PipelineRun): string {
    const parts = [run.workflow];
    if (run.pull) parts.push(`PR #${run.pull}`);
    return parts.join(' · ');
  }

  protected open(url: string): void {
    void openUrl(url);
  }
}
