import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  output,
  signal,
} from '@angular/core';

import type { RefInfo } from '../../core/ipc/bindings/RefInfo';
import type { StashAction } from '../../core/ipc/bindings/StashAction';
import type { StashInfo } from '../../core/ipc/bindings/StashInfo';
import { PipelinesStore } from '../../core/forge/pipelines.store';
import { IpcService } from '../../core/ipc/ipc.service';
import { BranchDrag } from '../../core/repo/branch-drag';
import { isFilterActive, isVisible } from '../../core/repo/graph-filter';
import { previewMessage } from '../../core/repo/merge-preview';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';
import { ProviderBadge, githubKind } from '../../core/ui/provider';
import { RemoteConflicts } from './remote-conflicts';

@Component({
  selector: 'app-sidebar',
  templateUrl: './sidebar.html',
  styleUrl: './sidebar.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
  host: {
    '(document:click)': 'menu.set(undefined)',
    '(document:keydown.escape)': 'menu.set(undefined)',
  },
})
export class Sidebar {
  protected readonly githubKind = githubKind;
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);
  protected readonly ci = inject(PipelinesStore);
  protected readonly drag = inject(BranchDrag);
  private readonly remoteConflicts = inject(RemoteConflicts);

  /** Arquivos que vão conflitar ao integrar o upstream, por branch local. */
  protected conflictsWithRemote(name: string): string[] {
    return this.remoteConflicts.files()[name] ?? [];
  }

  protected conflictTitle(r: RefInfo): string {
    return `Integrar ${r.upstream} vai gerar conflito em: ${this.conflictsWithRemote(r.name).join(', ')}`;
  }

  private readonly refs = computed(() => this.store.status()?.refs ?? []);
  protected readonly locals = computed(() => this.refs().filter((r) => r.kind === 'local'));
  protected readonly remotes = computed(() => this.refs().filter((r) => r.kind === 'remote'));
  protected readonly tags = computed(() => this.refs().filter((r) => r.kind === 'tag'));
  protected readonly stashes = computed(() => this.store.status()?.stashes ?? []);
  protected readonly filterActive = computed(() => isFilterActive(this.store.graphFilter()));

  /** Ref (nome completo) com o menu de ações aberto. */
  protected readonly menu = signal<string | undefined>(undefined);
  /** Pede à janela para conectar ou desconectar a conta do GitHub. */
  readonly connect = output();
  readonly disconnect = output();

  protected toggleMenu(event: Event, ref: string): void {
    event.stopPropagation();
    event.preventDefault();
    this.menu.update((m) => (m === ref ? undefined : ref));
  }

  /** Cor estável por nome, para a bolinha da branch. */
  protected dot(name: string): string {
    let h = 0;
    for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) | 0;
    return `var(--lane-${Math.abs(h) % 8})`;
  }

  protected showWip(): void {
    this.store.view.set('history');
    this.store.selectedCommit.set(undefined);
  }

  /** Volta ao grafo com o commit do HEAD selecionado. */
  protected showHistory(): void {
    this.store.view.set('history');
    const head = this.store.status()?.working.head;
    if (!this.store.selectedCommit() && head) this.store.selectedCommit.set(head);
  }

  private id(): number {
    const r = this.store.repo();
    if (!r) throw new Error('nenhum repositório aberto');
    return r.id;
  }

  protected reveal(ref: RefInfo): void {
    void this.store.reveal(ref.target);
  }

  protected switchTo(ref: RefInfo): void {
    const repo = this.id();
    void this.store.run(() =>
      ref.kind === 'remote'
        ? this.ipc.call('checkout_remote', { repo, branch: ref.name })
        : this.ipc.call('checkout', { repo, branch: ref.name }),
    );
  }

  protected async merge(ref: RefInfo): Promise<void> {
    const current = this.store.currentBranch() ?? 'HEAD';
    const preview = await this.ipc
      .call('merge_preview', { repo: this.id(), ours: current, theirs: ref.name })
      .catch(() => undefined);
    if (
      !(await this.dialogs.confirm(
        `Merge de ${ref.name} em ${current}?`,
        previewMessage(preview),
        'Merge',
      ))
    )
      return;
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

  protected branchVisible(name: string): boolean {
    return isVisible(this.store.graphFilter(), name);
  }

  protected toggleVisible(ref: RefInfo, ev?: Event): void {
    ev?.stopPropagation();
    this.menu.set(undefined);
    void this.store.toggleBranchVisible(ref.name);
  }

  protected isolate(ref: RefInfo): void {
    this.menu.set(undefined);
    void this.store.isolateBranch(ref.name);
  }

  protected showAll(): void {
    this.menu.set(undefined);
    void this.store.showAllBranches();
  }
}
