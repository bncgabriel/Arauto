import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { open as openDialog } from '@tauri-apps/plugin-dialog';

import { AccountsStore } from '../../core/forge/accounts.store';
import type { NetProbe } from '../../core/ipc/bindings/NetProbe';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { NetworkSettings } from '../../core/settings/network';
import { type ProxyMode, SettingsStore } from '../../core/settings/settings.store';

/** Seção "Rede e certificados": proxy, tempo limite, certificados e teste. */
@Component({
  selector: 'app-network-settings',
  templateUrl: './network-settings.html',
  styleUrl: './settings-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class NetworkSettingsSection {
  private readonly ipc = inject(IpcService);
  private readonly accounts = inject(AccountsStore);
  private readonly store = inject(RepoStore);
  protected readonly settings = inject(SettingsStore);
  protected readonly net = inject(NetworkSettings);

  protected readonly modes: [ProxyMode, string][] = [
    ['system', 'Usar o do sistema'],
    ['manual', 'Manual'],
    ['off', 'Sem proxy'],
  ];
  protected readonly timeouts = [10, 30, 60, 120];

  protected readonly testing = signal(false);
  protected readonly probes = signal<NetProbe[]>([]);

  /** Hosts para testar: os públicos e os das contas e do repositório aberto. */
  protected readonly hosts = computed(() => {
    const set = new Set(['github.com', 'gitlab.com']);
    const gh = this.accounts.github();
    if (gh) set.add(gh.host);
    const forge = this.store.forge();
    if (forge) set.add(forge.host);
    return [...set];
  });

  protected async test(): Promise<void> {
    this.testing.set(true);
    try {
      this.probes.set(await this.ipc.call('network_test', { hosts: this.hosts() }));
    } finally {
      this.testing.set(false);
    }
  }

  protected async addCert(): Promise<void> {
    const path = await openDialog({
      title: 'Adicionar certificado',
      filters: [{ name: 'Certificado', extensions: ['pem', 'crt', 'cer'] }],
    });
    if (typeof path === 'string') await this.net.addCert(path);
  }

  protected text(event: Event): string {
    return (event.target as HTMLInputElement | HTMLSelectElement).value;
  }
}
