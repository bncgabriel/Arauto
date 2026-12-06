import { Injectable, inject, signal } from '@angular/core';

import type { ForgeAccount } from '../ipc/bindings/ForgeAccount';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';
import { DialogService } from '../ui/dialog.service';

export const GITHUB_HOST = 'github.com';

/**
 * Contas conectadas, independentes do repositório aberto. Por enquanto só o
 * GitHub.com, com token pessoal guardado no cofre de senhas do sistema.
 */
@Injectable({ providedIn: 'root' })
export class AccountsStore {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  private readonly store = inject(RepoStore);

  readonly github = signal<ForgeAccount | undefined>(undefined);

  /** Lê a conta guardada (sem rede). */
  async load(): Promise<void> {
    if (!this.ipc.available) return;
    try {
      this.github.set((await this.ipc.call('forge_account', { host: GITHUB_HOST })) ?? undefined);
    } catch {
      // Sem cofre de senhas: o app funciona sem a conta.
      this.github.set(undefined);
    }
  }

  /** Pede um token pessoal, valida no GitHub e guarda no cofre do sistema. */
  async connect(host = this.store.forge()?.host ?? GITHUB_HOST): Promise<boolean> {
    const r = await this.dialogs.open({
      title: 'Conectar ao GitHub',
      message:
        'Cole um token pessoal (personal access token). Ele fica no cofre de senhas do sistema ' +
        'e é usado para push, pull e fetch por HTTPS, para listar seus repositórios e, depois, ' +
        'pelos pull requests.\n' +
        'Token fine-grained: dê acesso aos repositórios com "Contents: Read and write" ' +
        'e "Pull requests: Read and write". Token clássico: escopo "repo".',
      help: `https://${host}/settings/personal-access-tokens/new`,
      fields: [{ label: 'Token', placeholder: 'github_pat_… ou ghp_…', secret: true }],
      confirmText: 'Conectar',
    });
    const token = r?.values[0]?.trim();
    if (!token) return false;
    const account = await this.store.run(() => this.ipc.call('forge_login', { host, token }));
    if (!account) return false;
    if (host === GITHUB_HOST) this.github.set(account);
    if (this.store.forge()?.host === host) this.store.account.set(account);
    return true;
  }

  async disconnect(host = this.store.forge()?.host ?? GITHUB_HOST): Promise<void> {
    const login = host === GITHUB_HOST ? this.github()?.login : this.store.account()?.login;
    const ok = await this.dialogs.confirm(
      `Desconectar ${login ?? 'a conta'}?`,
      'O token é apagado do cofre de senhas do sistema. Ele continua válido no GitHub até você revogá-lo lá.',
      'Desconectar',
      true,
    );
    if (!ok) return;
    await this.store.run(() => this.ipc.call('forge_logout', { host }));
    if (host === GITHUB_HOST) this.github.set(undefined);
    if (this.store.forge()?.host === host) this.store.account.set(undefined);
  }
}
