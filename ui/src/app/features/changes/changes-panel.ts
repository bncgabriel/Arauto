import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  linkedSignal,
  resource,
  signal,
} from '@angular/core';

import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { ChangeKind } from '../../core/ipc/bindings/ChangeKind';
import type { FileChange } from '../../core/ipc/bindings/FileChange';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';
import { DiffView, type HunkRequest } from '../diff/diff-view';

const KIND_LABEL: Record<ChangeKind, string> = {
  added: 'A',
  modified: 'M',
  deleted: 'D',
  renamed: 'R',
  copied: 'C',
  type_changed: 'T',
  untracked: 'U',
};

@Component({
  selector: 'app-changes-panel',
  imports: [DiffView],
  templateUrl: './changes-panel.html',
  styleUrl: './changes-panel.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ChangesPanel {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);

  protected readonly message = signal('');
  protected readonly amend = signal(false);

  private readonly files = computed(() => this.store.status()?.working.files ?? []);
  protected readonly conflicted = computed(() => this.files().filter((f) => f.conflicted));
  protected readonly unstaged = computed(() =>
    this.files().filter((f) => !f.conflicted && f.unstaged),
  );
  protected readonly staged = computed(() => this.files().filter((f) => !f.conflicted && f.staged));

  /** Id do repositório, sem depender da troca do resumo a cada atualização do grafo. */
  private readonly openRepoId = computed(() => this.store.repo()?.id);

  protected readonly diff = resource({
    params: () => {
      const repo = this.openRepoId();
      const sel = this.store.selectedChange();
      // Recarrega quando o status muda (o diff pode ter mudado junto); o
      // status só é trocado quando muda de fato.
      this.store.status();
      return repo !== undefined && sel ? { repo, ...sel } : undefined;
    },
    loader: ({ params }) => this.ipc.call('file_diff', params),
  });
  /** Diff exibido: enquanto recarrega o mesmo arquivo, mantém o anterior em vez de sumir. */
  protected readonly shownDiff = linkedSignal<FileDiff | undefined, FileDiff | undefined>({
    source: () => (this.diff.hasValue() ? this.diff.value() : undefined),
    computation: (value, previous) => {
      if (value) return value;
      const sel = this.store.selectedChange();
      const prev = previous?.value;
      return this.diff.isLoading() && prev && sel?.path === prev.path ? prev : undefined;
    },
  });

  constructor() {
    // Ao ligar o amend, traz a mensagem do último commit.
    effect(async () => {
      const repo = this.store.repo();
      if (!this.amend() || !repo) return;
      const msg = await this.store.run(() =>
        this.ipc.call('last_commit_message', { repo: repo.id }),
      );
      if (msg !== undefined && !this.message().trim()) this.message.set(msg);
    });
    // Arquivo selecionado sumiu da lista (commitado, descartado): limpa a seleção.
    effect(() => {
      const sel = this.store.selectedChange();
      if (!sel) return;
      const still = this.files().some(
        (f) => f.path === sel.path && (sel.staged ? !!f.staged : !!f.unstaged || f.conflicted),
      );
      if (!still) this.store.selectedChange.set(undefined);
    });
  }

  protected kind(k: ChangeKind | undefined): string {
    return k ? KIND_LABEL[k] : '';
  }

  protected isSelected(f: FileChange, staged: boolean): boolean {
    const s = this.store.selectedChange();
    return !!s && s.path === f.path && s.staged === staged;
  }

  protected select(f: FileChange, staged: boolean): void {
    this.store.selectedChange.set({
      path: f.path,
      staged,
      untracked: !staged && f.unstaged === 'untracked',
    });
  }

  private repoId(): number {
    const r = this.store.repo();
    if (!r) throw new Error('nenhum repositório aberto');
    return r.id;
  }

  protected stage(paths: string[]): void {
    if (paths.length)
      void this.store.run(() => this.ipc.call('stage_paths', { repo: this.repoId(), paths }));
  }

  protected unstage(paths: string[]): void {
    if (paths.length)
      void this.store.run(() => this.ipc.call('unstage_paths', { repo: this.repoId(), paths }));
  }

  protected async discard(files: FileChange[]): Promise<void> {
    if (!files.length) return;
    const untracked = files.filter((f) => f.unstaged === 'untracked').map((f) => f.path);
    const tracked = files.filter((f) => f.unstaged !== 'untracked').map((f) => f.path);
    const what = files.length === 1 ? files[0].path : `${files.length} arquivos`;
    const ok = await this.dialogs.confirm(
      'Descartar alterações?',
      `As alterações em ${what} serão perdidas.` +
        (untracked.length ? ' Arquivos não rastreados serão apagados.' : '') +
        ' Isso não pode ser desfeito.',
      'Descartar',
      true,
    );
    if (ok)
      await this.store.run(() =>
        this.ipc.call('discard_paths', { repo: this.repoId(), tracked, untracked }),
      );
  }

  protected async ignore(f: FileChange): Promise<void> {
    const pattern = await this.dialogs.prompt(
      'Ignorar arquivo',
      { label: 'Padrão para o .gitignore', value: f.path },
      'Ignorar',
    );
    if (pattern)
      await this.store.run(() => this.ipc.call('ignore_pattern', { repo: this.repoId(), pattern }));
  }

  protected onHunk(req: HunkRequest): void {
    const sel = this.store.selectedChange();
    if (!sel) return;
    void (async () => {
      if (
        req.action === 'discard' &&
        !(await this.dialogs.confirm(
          'Descartar trecho?',
          'As linhas deste trecho voltam ao estado do stage. Isso não pode ser desfeito.',
          'Descartar',
          true,
        ))
      ) {
        return;
      }
      await this.store.run(() =>
        this.ipc.call('apply_hunk', { repo: this.repoId(), path: sel.path, ...req }),
      );
    })();
  }

  protected canCommit(): boolean {
    return (
      !!this.message().trim() && (this.staged().length > 0 || this.amend()) && !this.store.busy()
    );
  }

  protected async commit(): Promise<void> {
    if (!this.canCommit()) return;
    const done = await this.store.run(async () => {
      await this.ipc.call('commit', {
        repo: this.repoId(),
        message: this.message(),
        amend: this.amend(),
      });
      return true;
    });
    if (done) {
      this.message.set('');
      this.amend.set(false);
    }
  }

  protected commitKey(event: KeyboardEvent): void {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void this.commit();
    }
  }

  protected paths(files: FileChange[]): string[] {
    return files.map((f) => f.path);
  }
}
