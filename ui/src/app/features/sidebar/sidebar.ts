import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  output,
  resource,
  signal,
  untracked,
} from '@angular/core';

import type { RefInfo } from '../../core/ipc/bindings/RefInfo';
import type { StashAction } from '../../core/ipc/bindings/StashAction';
import type { StashInfo } from '../../core/ipc/bindings/StashInfo';
import type { Worktree } from '../../core/ipc/bindings/Worktree';
import { PipelinesStore } from '../../core/forge/pipelines.store';
import { IpcService } from '../../core/ipc/ipc.service';
import { BranchDrag } from '../../core/repo/branch-drag';
import { isFilterActive, isVisible } from '../../core/repo/graph-filter';
import { previewMessage } from '../../core/repo/merge-preview';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';
import { ProviderBadge, githubKind } from '../../core/ui/provider';
import { RemoteConflicts } from './remote-conflicts';
import { branchInUse, defaultWorktreePath, inUseMessage, worktreeLabel } from './worktrees';
import {
  submoduleActions,
  submoduleLabel,
  submodulePath,
  type SubmoduleAction,
} from './submodules';
import type { Submodule } from '../../core/ipc/bindings/Submodule';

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

  protected readonly worktrees = signal<Worktree[]>([]);
  protected readonly orphans = computed(() => this.worktrees().filter((w) => w.prunable).length);
  protected readonly worktreeLabel = worktreeLabel;

  constructor() {
    // A lista muda por ação daqui ou por fora (terminal); status e grafo avisam.
    effect(() => {
      this.store.repo();
      this.store.status();
      this.store.graphVersion();
      untracked(() => void this.loadWorktrees());
    });
  }

  /** Worktree que está com a branch aberta, quando não é esta pasta. */
  protected usedBy(branch: string): Worktree | undefined {
    return branchInUse(this.worktrees(), branch);
  }

  private async loadWorktrees(): Promise<void> {
    const r = this.store.repo();
    if (!r) {
      this.worktrees.set([]);
      return;
    }
    try {
      const list = await this.ipc.call('worktrees', { repo: r.id });
      if (this.store.repo()?.id === r.id) this.worktrees.set(list);
    } catch {
      if (this.store.repo()?.id === r.id) this.worktrees.set([]);
    }
  }

  protected openWorktree(w: Worktree): void {
    void this.store.open(w.path);
  }

  protected async addWorktree(): Promise<void> {
    const repo = this.store.repo();
    if (!repo) return;
    const first = await this.dialogs.open({
      title: 'Nova worktree',
      message: 'Uma pasta a mais com outra branch, sem trocar a que está aberta aqui.',
      fields: [{ label: 'Branch', placeholder: 'feature/minha-ideia' }],
      checks: [
        { label: 'Criar branch nova (a partir do HEAD)', value: true },
        { label: 'Abrir em nova aba', value: true },
      ],
      confirmText: 'Continuar',
    });
    const branch = first?.values[0]?.trim();
    if (!first || !branch) return;
    const path = await this.dialogs.prompt(
      'Pasta da worktree',
      { label: 'Pasta', value: defaultWorktreePath(repo.path, branch) },
      'Criar',
    );
    if (!path) return;
    await this.store.run(() =>
      this.ipc.call('worktree_add', {
        repo: repo.id,
        path,
        branch,
        new_branch: first.checks[0],
      }),
    );
    if (this.store.error()) return;
    await this.loadWorktrees();
    const created = this.worktrees().find((w) => w.branch === branch);
    if (first.checks[1] && created) await this.store.open(created.path);
  }

  protected async removeWorktree(w: Worktree): Promise<void> {
    const r = await this.dialogs.open({
      title: `Remover a worktree ${worktreeLabel(w)}?`,
      message: `A pasta ${w.path} é apagada. A branch continua no repositório.`,
      fields: [],
      checks: [{ label: 'Forçar (perde alterações não commitadas)', value: false }],
      confirmText: 'Remover',
      danger: true,
    });
    if (!r) return;
    const id = this.id();
    await this.store.run(() =>
      this.ipc.call('worktree_remove', { repo: id, path: w.path, force: r.checks[0] }),
    );
    if (this.store.error()) return;
    if (this.store.tabs().some((t) => t.path === w.path)) await this.store.closeTab(w.path);
    await this.loadWorktrees();
  }

  protected async pruneWorktrees(): Promise<void> {
    const n = this.orphans();
    const ok = await this.dialogs.confirm(
      'Limpar worktrees órfãs?',
      `${n} worktree${n === 1 ? ' perdeu' : 's perderam'} a pasta. Só o registro no git é apagado.`,
      'Limpar',
    );
    if (!ok) return;
    const id = this.id();
    await this.store.run(() => this.ipc.call('worktree_prune', { repo: id }));
    await this.loadWorktrees();
  }

  protected readonly submoduleLabel = submoduleLabel;
  protected readonly submoduleActions = submoduleActions;

  /** Submódulos do repositório; recarrega quando o status muda e depois de atualizar. */
  private readonly repoId = computed(() => this.store.repo()?.id);
  protected readonly submodules = resource({
    params: () => {
      const repo = this.repoId();
      return repo === undefined ? undefined : { repo };
    },
    loader: ({ params }) => this.ipc.call('submodules', params),
  });
  private readonly reloadOnStatus = effect(() => {
    // `reload` mantém a lista na tela enquanto recarrega (trocar os parâmetros a esvaziaria).
    this.store.status();
    untracked(() => {
      if (this.repoId() !== undefined) this.submodules.reload();
    });
  });
  protected readonly submoduleList = computed<Submodule[]>(() =>
    this.submodules.hasValue() ? this.submodules.value() : [],
  );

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
    const other = ref.kind === 'local' ? this.usedBy(ref.name) : undefined;
    if (other) {
      this.store.error.set(inUseMessage(ref.name, other));
      return;
    }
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

  protected async submodule(s: Submodule, action: SubmoduleAction): Promise<void> {
    this.menu.set(undefined);
    if (action === 'open') {
      const root = this.store.repo()?.path;
      if (root) await this.store.open(submodulePath(root, s.path));
      return;
    }
    await this.store.run(() =>
      this.ipc.call('submodule_update', {
        repo: this.id(),
        paths: [s.path],
        init: action === 'init-update',
      }),
    );
    // A inicialização não muda o status do repositório: recarrega a lista aqui.
    this.submodules.reload();
  }

  protected submoduleActionLabel(action: SubmoduleAction): string {
    return { open: 'Abrir', update: 'Atualizar', 'init-update': 'Inicializar e atualizar' }[action];
  }
}
