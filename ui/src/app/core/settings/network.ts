import { Injectable, effect, inject, signal, untracked } from '@angular/core';

import type { NetInfo } from '../ipc/bindings/NetInfo';
import { IpcError, IpcService } from '../ipc/ipc.service';
import { SettingsStore } from './settings.store';

/** Proxy manual com esquema e host (o backend confere de novo). */
export function validProxyUrl(url: string): boolean {
  return /^(https?|socks5h?):\/\/[^\s/]{3,}/.test(url.trim());
}

/**
 * Leva proxy, tempo limite e certificados ao backend, que aplica no cliente
 * HTTP e nos comandos de rede do git. Roda ao iniciar e a cada mudança.
 */
@Injectable({ providedIn: 'root' })
export class NetworkSettings {
  private readonly ipc = inject(IpcService);
  private readonly settings = inject(SettingsStore);

  readonly info = signal<NetInfo | undefined>(undefined);
  readonly error = signal<string | undefined>(undefined);

  constructor() {
    if (!this.ipc.available) return;
    effect(() => {
      const s = this.settings.value();
      const args = {
        mode: s.proxyMode,
        url: s.proxyUrl,
        noProxy: s.noProxy,
        timeoutSecs: s.timeoutSecs,
      };
      untracked(() => void this.configure(args));
    });
  }

  private async configure(args: {
    mode: string;
    url: string;
    noProxy: string;
    timeoutSecs: number;
  }): Promise<void> {
    // URL manual incompleta (ainda digitando): mantém o que estava valendo.
    if (args.mode === 'manual' && !validProxyUrl(args.url)) {
      this.error.set('Endereço do proxy inválido (ex.: http://proxy.empresa.dev:3128)');
      return;
    }
    await this.apply(() => this.ipc.call('network_configure', args));
  }

  async addCert(path: string): Promise<void> {
    await this.apply(() => this.ipc.call('cert_add', { path }));
  }

  async removeCert(name: string): Promise<void> {
    await this.apply(() => this.ipc.call('cert_remove', { name }));
  }

  private async apply(call: () => Promise<NetInfo>): Promise<void> {
    try {
      this.info.set(await call());
      this.error.set(undefined);
    } catch (e) {
      this.error.set(e instanceof IpcError ? e.message : String(e));
    }
  }
}
