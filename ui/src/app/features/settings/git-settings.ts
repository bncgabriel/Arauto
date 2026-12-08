import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  resource,
  signal,
} from '@angular/core';

import type { ConfigEntry } from '../../core/ipc/bindings/ConfigEntry';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { SettingsStore } from '../../core/settings/settings.store';
import { shortPath } from '../../core/ui/format';

/** Seção "Git e assinatura": executáveis, autor, assinatura e comportamento. */
@Component({
  selector: 'app-git-settings',
  templateUrl: './git-settings.html',
  styleUrl: './settings-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GitSettings {
  private readonly ipc = inject(IpcService);
  protected readonly store = inject(RepoStore);
  protected readonly settings = inject(SettingsStore);

  protected readonly error = signal<string | undefined>(undefined);
  protected readonly shortPath = shortPath;

  protected readonly setup = resource({
    loader: () => this.ipc.call('git_setup', {}),
  });

  protected readonly sshKeys = resource({
    loader: () => this.ipc.call('ssh_public_keys', {}),
  });

  protected readonly config = resource({
    params: () => this.store.repo()?.id,
    loader: ({ params }) => this.ipc.call('repo_config', { repo: params }),
  });

  private readonly entries = computed(() => {
    const map = new Map<string, ConfigEntry>();
    for (const e of this.config.hasValue() ? this.config.value() : []) map.set(e.key, e);
    return map;
  });

  /** Valor em uso. */
  protected value(key: string): string {
    return this.entries().get(key)?.value ?? '';
  }

  /** Valor gravado só neste repositório. */
  protected local(key: string): string | undefined {
    return this.entries().get(key)?.local;
  }

  /** O valor em uso vem de fora do repositório (config global ou do sistema). */
  protected inherited(key: string): boolean {
    const e = this.entries().get(key);
    return !!e?.value && e.local === undefined;
  }

  protected readonly signing = computed(() =>
    /^(true|yes|on|1)$/i.test(this.value('commit.gpgsign')),
  );
  protected readonly format = computed(() => this.value('gpg.format') || 'openpgp');

  /** A chave escolhida não está na lista de `~/.ssh`. */
  protected readonly customKey = computed(() => {
    const key = this.value('user.signingkey');
    const keys = this.sshKeys.hasValue() ? this.sshKeys.value() : [];
    return !!key && !keys.includes(key);
  });

  protected async set(key: string, value: string | null): Promise<void> {
    const repo = this.store.repo()?.id;
    if (repo === undefined) return;
    this.error.set(undefined);
    try {
      await this.ipc.call('repo_config_set', { repo, key, value });
    } catch (e) {
      this.error.set(e instanceof Error ? e.message : String(e));
    }
    this.config.reload();
  }

  protected text(event: Event): string {
    return (event.target as HTMLInputElement | HTMLSelectElement).value;
  }

  protected checked(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }
}
