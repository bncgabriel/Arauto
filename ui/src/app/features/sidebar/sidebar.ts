import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';

import type { RefInfo } from '../../core/ipc/bindings/RefInfo';
import type { StashAction } from '../../core/ipc/bindings/StashAction';
import type { StashInfo } from '../../core/ipc/bindings/StashInfo';
import { IpcService } from '../../core/ipc/ipc.service';
import { BranchDrag } from '../../core/repo/branch-drag';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';

@Component({
  selector: 'app-sidebar',
  templateUrl: './sidebar.html',
  styleUrl: './sidebar.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Sidebar {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);
  protected readonly drag = inject(BranchDrag);

  private readonly refs = computed(() => this.store.status()?.refs ?? []);
  protected readonly locals = computed(() => this.refs().filter((r) => r.kind === 'local'));
  protected readonly remotes = computed(() => this.refs().filter((r) => r.kind === 'remote'));
  protected readonly tags = computed(() => this.refs().filter((r) => r.kind === 'tag'));
  protected readonly stashes = computed(() => this.store.status()?.stashes ?? []);

  private id(): number {
    const r = this.store.repo();
    if (!r) throw new Error('nenhum repositório aberto');
    return r.id;
  }

  protected reveal(ref: RefInfo): void {
    void this.store.reveal(ref.target);
  }

  protected checkout(ref: RefInfo): void {
    const repo = this.id();
    void this.store.run(() =>
      ref.kind === 'remote'
        ? this.ipc.call('checkout_remote', { repo, branch: ref.name })
        : this.ipc.call('checkout', { repo, branch: ref.name }),
    );
  }

  protected async merge(ref: RefInfo): Promise<void> {
    const current = this.store.currentBranch() ?? 'HEAD';
    if (!(await this.dialogs.confirm(`Merge de ${ref.name} em ${current}?`, '', 'Merge'))) return;
    await this.store.run(() => this.ipc.call('merge', { repo: this.id(), rev: ref.name }));
  }

  protected async rebase(ref: RefInfo): Promise<void> {
    const current = this.store.currentBranch() ?? 'HEAD';
    const ok = await this.dialogs.confirm(
      `Rebase de ${current} sobre ${ref.name}?`,
      'Os commits da branch atual são recriados em cima de ' +
        ref.name +
        '. Se ela já foi enviada, o próximo push precisará ser forçado.',
      'Rebase',
    );
    if (ok)
      await this.store.run(() => this.ipc.call('rebase', { repo: this.id(), onto: ref.name }));
  }

  protected async rename(ref: RefInfo): Promise<void> {
    const name = await this.dialogs.prompt(
      'Renomear branch',
      { label: 'Novo nome', value: ref.name },
      'Renomear',
    );
    if (name && name !== ref.name) {
      await this.store.run(() =>
        this.ipc.call('rename_branch', { repo: this.id(), old: ref.name, new: name }),
      );
    }
  }

  protected async remove(ref: RefInfo): Promise<void> {
    if (ref.kind === 'remote') {
      const ok = await this.dialogs.confirm(
        `Apagar ${ref.name} no servidor?`,
        'A branch é apagada no remoto para todo mundo.',
        'Apagar no remoto',
        true,
      );
      if (ok)
        await this.store.run(() =>
          this.ipc.call('delete_remote_branch', { repo: this.id(), name: ref.name }),
        );
      return;
    }
    if (ref.kind === 'tag') {
      if (
        await this.dialogs.confirm(
          `Apagar a tag ${ref.name}?`,
          'Só a tag local; no remoto ela continua.',
          'Apagar',
          true,
        )
      ) {
        await this.store.run(() =>
          this.ipc.call('delete_tag', { repo: this.id(), name: ref.name }),
        );
      }
      return;
    }
    const r = await this.dialogs.open({
      title: `Apagar a branch ${ref.name}?`,
      message: 'Sem forçar, o git recusa se ela tiver commits que não estão em outra branch.',
      fields: [],
      checks: [{ label: 'Forçar (perde commits não mesclados)', value: false }],
      confirmText: 'Apagar',
      danger: true,
    });
    if (r)
      await this.store.run(() =>
        this.ipc.call('delete_branch', { repo: this.id(), name: ref.name, force: r.checks[0] }),
      );
  }

  protected async pushTag(ref: RefInfo): Promise<void> {
    const remote = this.store.status()?.remotes[0];
    if (!remote) {
      this.store.error.set('O repositório não tem remoto configurado');
      return;
    }
    await this.store.run(() =>
      this.ipc.call('push_tag', { repo: this.id(), remote, name: ref.name }),
    );
  }

  protected async stash(s: StashInfo, action: StashAction): Promise<void> {
    if (
      action === 'drop' &&
      !(await this.dialogs.confirm(
        'Apagar stash?',
        s.message + '\nIsso não pode ser desfeito.',
        'Apagar',
        true,
      ))
    ) {
      return;
    }
    await this.store.run(() =>
      this.ipc.call('stash_action', { repo: this.id(), index: s.index, action }),
    );
  }

  protected track(r: RefInfo): string {
    if (r.upstream_gone) return 'upstream apagado';
    const parts = [];
    if (r.ahead) parts.push(`↑${r.ahead}`);
    if (r.behind) parts.push(`↓${r.behind}`);
    return parts.join(' ');
  }
}
