import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  output,
  resource,
  signal,
} from '@angular/core';
import { open as openDialog } from '@tauri-apps/plugin-dialog';

import { AccountsStore, GITHUB_HOST } from '../../core/forge/accounts.store';
import type { AccountRepo } from '../../core/ipc/bindings/AccountRepo';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { laneFor, relativeTime } from '../../core/ui/format';
import { ProviderBadge } from '../../core/ui/provider';

const BASE_KEY = 'arauto.cloneBase';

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
  protected readonly accounts = inject(AccountsStore);
  protected readonly store = inject(RepoStore);

  readonly closed = output();

  protected readonly tab = signal<'accounts' | 'url'>(this.accounts.github() ? 'accounts' : 'url');
  protected readonly filter = signal('');
  protected readonly picked = signal<AccountRepo | undefined>(undefined);
  protected readonly url = signal('');
  protected readonly ssh = signal(false);
  protected readonly base = signal(localStorage.getItem(BASE_KEY) || '~');
  /** Pasta digitada à mão; senão segue o repositório escolhido. */
  protected readonly customDest = signal<string | undefined>(undefined);
  protected readonly submodules = signal(true);
  protected readonly shallow = signal(false);
  protected readonly working = signal(false);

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
    if (this.tab() === 'url') return this.url().trim();
    const r = this.picked();
    return r ? (this.ssh() ? r.ssh_url : r.clone_url) : '';
  });

  protected readonly dest = computed(() => {
    const custom = this.customDest();
    if (custom !== undefined) return custom;
    const name = repoNameFromUrl(this.source());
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
    localStorage.setItem(BASE_KEY, dir);
    this.customDest.set(undefined);
  }

  protected async clone(): Promise<void> {
    const url = this.source();
    const dest = this.dest().trim();
    if (!url || !dest || this.working()) return;
    this.working.set(true);
    const ok = await this.store.clone(url, dest, {
      submodules: this.submodules(),
      shallow: this.shallow(),
    });
    this.working.set(false);
    if (ok) this.closed.emit();
  }
}
