import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  linkedSignal,
  output,
  resource,
  signal,
  untracked,
} from '@angular/core';
import { open as openDialog } from '@tauri-apps/plugin-dialog';

import { AccountsStore, GITHUB_HOST } from '../../core/forge/accounts.store';
import type { AccountRepo } from '../../core/ipc/bindings/AccountRepo';
import { IpcService } from '../../core/ipc/ipc.service';
import { JobsStore } from '../../core/jobs/jobs.store';
import { RepoStore } from '../../core/repo/repo.store';
import { SettingsStore } from '../../core/settings/settings.store';
import { laneFor, relativeTime } from '../../core/ui/format';
import { ProviderBadge } from '../../core/ui/provider';
import {
  type ClonePhase,
  type CloneProgress,
  describeTarget,
  overallPercent,
  parseCloneInput,
  parseCloneProgress,
} from './clone-url';

const VISIBILITY: Record<string, string> = {
  public: 'público',
  private: 'privado',
  internal: 'interno',
};

/** Nome da pasta a partir da URL (`…/projeto.git` → `projeto`). */
export function repoNameFromUrl(url: string): string {
  const last = url.trim().replace(/\/+$/, '').split(/[/:]/).pop() ?? '';
  return last.replace(/\.git$/, '');
}

const PHASE_LABEL: Record<ClonePhase, string> = {
  connect: 'Conectado',
  receive: 'Recebendo objetos',
  resolve: 'Resolvendo deltas',
  checkout: 'Atualizando arquivos',
  lfs: 'Arquivos LFS',
};
const ORDER: ClonePhase[] = ['connect', 'receive', 'resolve', 'checkout', 'lfs'];

const UNITS: Record<string, number> = { B: 1, KiB: 1024, MiB: 1024 ** 2, GiB: 1024 ** 3 };

/** "182.00 MiB" → bytes. */
function bytes(text: string | undefined): number | undefined {
  const m = /^([\d.]+) (\w+)/.exec(text ?? '');
  return m && UNITS[m[2]] ? Number(m[1]) * UNITS[m[2]] : undefined;
}

function size(n: number): string {
  if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(1)} GB`;
  if (n >= 1024 ** 2) return `${Math.round(n / 1024 ** 2)} MB`;
  return `${Math.max(1, Math.round(n / 1024))} KB`;
}

/** Diálogo "Clonar repositório": das contas conectadas ou por URL. */
@Component({
  selector: 'app-clone-dialog',
  templateUrl: './clone-dialog.html',
  styleUrl: './clone-dialog.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
  host: { '(document:keydown.escape)': 'closed.emit()' },
})
export class CloneDialog {
  private readonly ipc = inject(IpcService);
  private readonly jobs = inject(JobsStore);
  protected readonly accounts = inject(AccountsStore);
  protected readonly store = inject(RepoStore);

  readonly closed = output();

  protected readonly tab = signal<'accounts' | 'url'>(this.accounts.github() ? 'accounts' : 'url');
  protected readonly filter = signal('');
  protected readonly picked = signal<AccountRepo | undefined>(undefined);
  protected readonly url = signal('');
  protected readonly ssh = signal(false);
  private readonly settings = inject(SettingsStore);
  protected readonly base = signal(this.settings.value().cloneDir || '~');
  /** Pasta digitada à mão; senão segue o repositório escolhido. */
  protected readonly customDest = signal<string | undefined>(undefined);
  protected readonly submodules = signal(true);
  protected readonly shallow = signal(false);
  protected readonly working = signal(false);
  /** Destino do clone em andamento, para achar o job na fila. */
  protected readonly running = signal<string | undefined>(undefined);
  /** Fases já vistas (a de LFS só aparece se o repositório usa). */
  private readonly seen = signal<ReadonlySet<ClonePhase>>(new Set());
  private destroyed = false;

  constructor() {
    inject(DestroyRef).onDestroy(() => (this.destroyed = true));
    effect(() => {
      const phase = this.progress()?.phase;
      if (phase && !untracked(this.seen).has(phase)) {
        this.seen.update((s) => new Set(s).add(phase));
      }
    });
  }

  /** O que foi colado no campo "Endereço". */
  protected readonly target = computed(() => parseCloneInput(this.url()));
  protected readonly recognized = computed(() => {
    const t = this.target();
    return t ? describeTarget(t) : undefined;
  });

  protected readonly job = computed(() => {
    const dest = this.running();
    if (!dest) return undefined;
    return [...this.jobs.all()]
      .reverse()
      .find((j) => j.label === 'Clonar repositório' && j.repo === dest);
  });

  /**
   * Progresso que só avança: linhas `remote: …` chegam misturadas depois de
   * "Receiving objects" e não podem voltar a fase para "Conectado".
   */
  protected readonly progress = linkedSignal<string | undefined, CloneProgress | undefined>({
    source: () => this.job()?.message,
    computation: (message, previous) => {
      const next = parseCloneProgress(message);
      const before = previous?.value;
      if (!next) return before;
      if (before && ORDER.indexOf(next.phase) < ORDER.indexOf(before.phase)) return before;
      return next;
    },
  });

  protected readonly percent = computed(() => overallPercent(this.progress()));

  protected readonly phases = computed(() => {
    const current = this.progress()?.phase;
    const at = current ? ORDER.indexOf(current) : -1;
    return ORDER.filter((ph) => ph !== 'lfs' || this.seen().has('lfs')).map((ph) => {
      const i = ORDER.indexOf(ph);
      const p = this.progress();
      return {
        label: PHASE_LABEL[ph],
        state: i < at ? 'done' : i === at ? 'current' : 'todo',
        percent: i === at && ph !== 'connect' ? p?.percent : undefined,
      };
    });
  });

  /** "182 MB de 284 MB · 12 MB/s · cerca de 9 s restantes". */
  protected readonly stats = computed(() => {
    const p = this.progress();
    if (p?.phase !== 'receive' || !p.received) return undefined;
    const got = bytes(p.received);
    const speed = bytes(p.speed);
    if (got === undefined) return undefined;
    const parts = [size(got)];
    if (p.percent && p.percent > 0 && p.percent < 100) {
      const total = (got * 100) / p.percent;
      parts[0] = `${size(got)} de ${size(total)}`;
      if (speed) {
        const left = Math.round((total - got) / speed);
        parts.push(`${size(speed)}/s`);
        parts.push(
          left < 60
            ? `cerca de ${left} s restantes`
            : `cerca de ${Math.round(left / 60)} min restantes`,
        );
      }
    } else if (speed) {
      parts.push(`${size(speed)}/s`);
    }
    return parts.join(' · ');
  });

  protected readonly repos = resource({
    params: () => (this.tab() === 'accounts' && this.accounts.github() ? GITHUB_HOST : undefined),
    loader: ({ params }) => this.ipc.call('forge_repos', { host: params }),
  });

  protected readonly shown = computed(() => {
    const q = this.filter().trim().toLowerCase();
    const list = this.repos.value() ?? [];
    return q ? list.filter((r) => r.full_name.toLowerCase().includes(q)) : list;
  });

  protected readonly source = computed(() => {
    if (this.tab() === 'url') return this.target()?.url ?? '';
    const r = this.picked();
    return r ? (this.ssh() ? r.ssh_url : r.clone_url) : '';
  });

  protected readonly dest = computed(() => {
    const custom = this.customDest();
    if (custom !== undefined) return custom;
    const path = this.tab() === 'url' ? this.target()?.path : undefined;
    const name = repoNameFromUrl(path ?? this.source());
    return name ? `${this.base().replace(/\/+$/, '')}/${name}` : '';
  });

  protected readonly lane = laneFor;

  protected visibility(v: string): string {
    return VISIBILITY[v] ?? v;
  }

  protected updated(iso: string): string {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? '' : `atualizado ${relativeTime(t / 1000)}`;
  }

  protected async choose(): Promise<void> {
    const dir = await openDialog({ directory: true, title: 'Pasta onde criar o clone' });
    if (typeof dir !== 'string') return;
    this.base.set(dir);
    this.settings.update({ cloneDir: dir });
    this.customDest.set(undefined);
  }

  protected async clone(): Promise<void> {
    const url = this.source();
    const dest = this.dest().trim();
    if (!url || !dest || this.working()) return;
    this.working.set(true);
    this.seen.set(new Set());
    this.progress.set(undefined);
    this.running.set(dest);
    const branch = this.tab() === 'url' ? this.target()?.branch : undefined;
    const ok = await this.store.clone(url, dest, {
      submodules: this.submodules(),
      shallow: this.shallow(),
      branch,
    });
    // Fechada no meio ("segundo plano"): o clone seguiu e já abriu a aba.
    if (this.destroyed) return;
    this.working.set(false);
    this.running.set(undefined);
    if (ok) this.closed.emit();
  }

  protected cancel(): void {
    const job = this.job();
    if (job) void this.ipc.call('job_cancel', { id: job.id });
  }
}
