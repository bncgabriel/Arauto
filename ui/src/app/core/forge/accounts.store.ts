import { Injectable, inject, signal } from '@angular/core';

import type { ForgeAccount } from '../ipc/bindings/ForgeAccount';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';
import { DialogService } from '../ui/dialog.service';

export const GITHUB_HOST = 'github.com';

/** Pedido aberto de "Adicionar conta". */
export interface AccountRequest {
  host: string;
  finish: (account: ForgeAccount | undefined) => void;
}

/**
 * Contas conectadas, independentes do repositório aberto. Por enquanto o
 * GitHub (pelo navegador ou com token pessoal), com o token no cofre de
 * senhas do sistema.
 */
@Injectable({ providedIn: 'root' })
export class AccountsStore {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  private readonly store = inject(RepoStore);

  readonly github = signal<ForgeAccount | undefined>(undefined);
  /** Esta versão tem o app registrado no GitHub para o login pelo navegador. */
  readonly browserLogin = signal(false);
  /** Diálogo "Adicionar conta" aberto. */
  readonly request = signal<AccountRequest | undefined>(undefined);

  /** Lê a conta guardada (sem rede). */
  async load(): Promise<void> {
    if (!this.ipc.available) return;
    try {
      this.browserLogin.set((await this.ipc.call('app_info')).github_browser_login);
      this.github.set((await this.ipc.call('forge_account', { host: GITHUB_HOST })) ?? undefined);
    } catch {
      // Sem cofre de senhas: o app funciona sem a conta.
      this.github.set(undefined);
    }
  }

  /** Abre "Adicionar conta"; resolve com a conta conectada ou `false` se cancelou. */
  connect(host = this.store.forge()?.host ?? GITHUB_HOST): Promise<boolean> {
    this.request()?.finish(undefined);
    return new Promise((resolve) => {
      this.request.set({
        host,
        finish: (account) => {
          this.request.set(undefined);
          if (account) this.adopt(host, account);
          resolve(!!account);
        },
      });
    });
  }

  /** Valida o token pessoal no provedor e guarda no cofre (lança o erro do núcleo). */
  loginWithToken(host: string, token: string): Promise<ForgeAccount> {
    return this.ipc.call('forge_login', { host, token: token.trim() });
  }

  private adopt(host: string, account: ForgeAccount): void {
    if (host === GITHUB_HOST) this.github.set(account);
    if (this.store.forge()?.host === host) this.store.account.set(account);
  }

  async disconnect(host = this.store.forge()?.host ?? GITHUB_HOST): Promise<void> {
    const login = host === GITHUB_HOST ? this.github()?.login : this.store.account()?.login;
    const ok = await this.dialogs.confirm(
      `Desconectar ${login ?? 'a conta'}?`,
      'O acesso é apagado do cofre de senhas do sistema. Para revogá-lo de vez, remova o Arauto em ' +
        'github.com → Settings → Applications (ou apague o token, se usou um).',
      'Desconectar',
      true,
    );
    if (!ok) return;
    await this.store.run(() => this.ipc.call('forge_logout', { host }));
    if (host === GITHUB_HOST) this.github.set(undefined);
    if (this.store.forge()?.host === host) this.store.account.set(undefined);
  }
}
