import { Injectable, computed, effect, inject, resource, signal, untracked } from '@angular/core';

import type { PipelineJob } from '../ipc/bindings/PipelineJob';
import type { PipelineRun } from '../ipc/bindings/PipelineRun';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';
import { SettingsStore } from '../settings/settings.store';
import { notify } from '../ui/notify';

export type RunFilter = 'all' | 'running' | 'failed' | 'mine';

/** Em andamento: na fila, rodando ou esperando aprovação. */
export function isActive(status: string): boolean {
  return status !== 'completed';
}

/** Situação para a tela: passou, falhou, cancelado, rodando, na fila ou pulado. */
export type RunState = 'success' | 'failure' | 'cancelled' | 'running' | 'queued' | 'skipped';

export function stateOf(item: { status: string; conclusion?: string }): RunState {
  if (item.status === 'in_progress') return 'running';
  if (isActive(item.status)) return 'queued';
  switch (item.conclusion) {
    case 'success':
    case 'neutral':
      return 'success';
    case 'cancelled':
      return 'cancelled';
    case 'skipped':
      return 'skipped';
    default:
      return 'failure';
  }
}

/** "3m12s", "48s", "1h05m". */
export function duration(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m${String(s % 60).padStart(2, '0')}s`;
  return `${Math.floor(m / 60)}h${String(m % 60).padStart(2, '0')}m`;
}

/** Segundos entre duas datas ISO (até agora, se `end` faltar). */
export function elapsed(start?: string, end?: string, now = Date.now()): number {
  if (!start) return 0;
  const to = end ? Date.parse(end) : now;
  return Math.max(0, (to - Date.parse(start)) / 1000);
}

/** Etapa de um job pelo nome: `build (linux)` e `build / windows` ficam em `build`. */
export function stageOf(name: string): string {
  return name.split(' / ')[0].split(' (')[0].trim() || name;
}

/** Jobs agrupados por etapa, na ordem em que aparecem. */
export function stages(jobs: readonly PipelineJob[]): { name: string; jobs: PipelineJob[] }[] {
  const out: { name: string; jobs: PipelineJob[] }[] = [];
  for (const job of jobs) {
    const name = stageOf(job.name);
    const stage = out.find((s) => s.name === name);
    if (stage) stage.jobs.push(job);
    else out.push({ name, jobs: [job] });
  }
  return out;
}

/** Duração média das últimas execuções bem-sucedidas do mesmo workflow. */
export function averageDuration(
  runs: readonly PipelineRun[],
  workflow: string,
): number | undefined {
  const done = runs
    .filter((r) => r.workflow === workflow && stateOf(r) === 'success' && r.started_at)
    .slice(0, 10)
    .map((r) => elapsed(r.started_at, r.updated_at));
  if (!done.length) return undefined;
  return done.reduce((a, b) => a + b, 0) / done.length;
}

/** Pipelines (GitHub Actions) do repositório aberto. */
@Injectable({ providedIn: 'root' })
export class PipelinesStore {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);
  private readonly settings = inject(SettingsStore);

  readonly filter = signal<RunFilter>('all');
  readonly selected = signal<number | undefined>(undefined);
  readonly selectedJob = signal<number | undefined>(undefined);
  /**
   * Escolha explícita de avisar (ou não) quando a execução terminar. Sem
   * escolha, avisa nas execuções da própria pessoa.
   */
  readonly watchChoice = signal<ReadonlyMap<number, boolean>>(new Map());
  /** Sobe a cada atualização automática, para refazer jobs e log. */
  private readonly tick = signal(0);

  readonly ready = computed(() => !!this.store.forge() && !!this.store.account());

  readonly list = resource({
    params: () => {
      const repo = this.store.repo();
      return repo && this.ready() ? { repo: repo.id } : undefined;
    },
    loader: ({ params }) => this.ipc.call('forge_runs', { repo: params.repo }),
  });

  private readonly runs = computed(() => (this.list.hasValue() ? this.list.value() : []));

  readonly runningCount = computed(() => this.runs().filter((r) => isActive(r.status)).length);
  readonly failedCount = computed(() => this.runs().filter((r) => stateOf(r) === 'failure').length);

  readonly shown = computed(() => {
    const me = this.store.account()?.login;
    const runs = this.runs();
    switch (this.filter()) {
      case 'running':
        return runs.filter((r) => isActive(r.status));
      case 'failed':
        return runs.filter((r) => stateOf(r) === 'failure');
      case 'mine':
        return runs.filter((r) => r.actor === me);
      default:
        return runs;
    }
  });

  readonly current = computed<PipelineRun | undefined>(() => {
    const list = this.shown();
    return list.find((r) => r.id === this.selected()) ?? list[0];
  });

  readonly jobs = resource({
    params: () => {
      const repo = this.store.repo();
      const run = this.current();
      if (!repo || !run || this.store.view() !== 'pipelines') return undefined;
      // Execução terminada não muda mais: não refaz a cada atualização.
      return {
        repo: repo.id,
        run: run.id,
        at: isActive(run.status) ? this.tick() : run.updated_at,
      };
    },
    loader: ({ params }) => this.ipc.call('forge_run_jobs', { repo: params.repo, run: params.run }),
  });

  readonly currentJob = computed<PipelineJob | undefined>(() => {
    const jobs = this.jobs.hasValue() ? this.jobs.value() : [];
    const chosen = jobs.find((j) => j.id === this.selectedJob());
    if (chosen) return chosen;
    return (
      jobs.find((j) => j.status === 'in_progress') ??
      jobs.find((j) => stateOf(j) === 'failure') ??
      jobs.at(-1)
    );
  });

  readonly log = resource({
    params: () => {
      const repo = this.store.repo();
      const job = this.currentJob();
      if (!repo || !job || this.store.view() !== 'pipelines') return undefined;
      // O GitHub só publica o log no fim; enquanto roda, os passos bastam.
      if (isActive(job.status)) return undefined;
      return { repo: repo.id, job: job.id, done: job.completed_at };
    },
    loader: ({ params }) => this.ipc.call('forge_job_log', { repo: params.repo, job: params.job }),
  });

  /** Situação anterior de cada execução, para avisar quando terminar. */
  private previous = new Map<number, string>();

  constructor() {
    // Atualiza sozinho: a cada 5 s na tela de pipelines enquanto houver
    // execução ativa, a cada 15 s fora dela (para o contador e os avisos).
    effect((onCleanup) => {
      if (!this.ready() || !this.runningCount()) return;
      const onPage = this.store.view() === 'pipelines';
      const timer = setInterval(
        () => {
          this.list.reload();
          this.tick.update((t) => t + 1);
        },
        onPage ? 5000 : 15000,
      );
      onCleanup(() => clearInterval(timer));
    });

    // Avisa quando uma execução acompanhada termina.
    effect(() => {
      const runs = this.runs();
      untracked(() => {
        for (const run of runs) {
          const before = this.previous.get(run.id);
          if (before && isActive(before) && !isActive(run.status) && this.shouldNotify(run)) {
            const state = stateOf(run);
            const word =
              state === 'success' ? 'passou' : state === 'cancelled' ? 'foi cancelado' : 'falhou';
            void notify(`${run.workflow} #${run.number} ${word}`, run.title);
          }
          this.previous.set(run.id, run.status);
        }
      });
    });

    // Repositório trocado: esquece seleção e histórico.
    effect(() => {
      this.store.repo();
      untracked(() => {
        this.selected.set(undefined);
        this.selectedJob.set(undefined);
        this.previous = new Map();
      });
    });
  }

  /** Avisa conforme as configurações: nenhum, só os acompanhados ou todos. */
  private shouldNotify(run: PipelineRun): boolean {
    const s = this.settings.value();
    return s.notifyPipelines && (!s.notifyOnlyWatched || this.isWatched(run));
  }

  isWatched(run: PipelineRun): boolean {
    return this.watchChoice().get(run.id) ?? run.actor === this.store.account()?.login;
  }

  setWatched(run: PipelineRun, on: boolean): void {
    this.watchChoice.update((map) => new Map(map).set(run.id, on));
  }

  select(run: number): void {
    this.selected.set(run);
    this.selectedJob.set(undefined);
  }

  refresh(): void {
    this.list.reload();
    this.tick.update((t) => t + 1);
  }

  private async act(action: (repo: number) => Promise<unknown>): Promise<boolean> {
    const repo = this.store.repo();
    if (!repo) return false;
    const ok = await this.store.run(async () => {
      await action(repo.id);
      return true;
    });
    if (ok) this.refresh();
    return !!ok;
  }

  cancel(run: PipelineRun): Promise<boolean> {
    return this.act((repo) => this.ipc.call('forge_run_cancel', { repo, run: run.id }));
  }

  rerunFailed(run: PipelineRun): Promise<boolean> {
    return this.act((repo) => this.ipc.call('forge_run_rerun_failed', { repo, run: run.id }));
  }

  rerunJob(job: PipelineJob): Promise<boolean> {
    return this.act((repo) => this.ipc.call('forge_job_rerun', { repo, job: job.id }));
  }
}
