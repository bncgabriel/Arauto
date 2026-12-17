import { NgTemplateOutlet } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  linkedSignal,
  resource,
  signal,
} from '@angular/core';

import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import { IpcService } from '../../core/ipc/ipc.service';
import { CommitData, lineCounts } from '../../core/repo/commit-data';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';
import { BlameView } from './blame-view';
import { DiffView, type HunkRequest } from './diff-view';
import { FileHistory } from './file-history';
import { LfsSupport } from './lfs-support';
import { lfsActions, suggestLfsPattern, type LfsAction } from './lfs';
import { ImageDiff } from './image-diff';
import { type ImageSides, imageMimeByPath, imageSides } from './image-type';

const MODE_KEY = 'arauto.diffMode';

/** Lados da imagem a mostrar para este arquivo, ou nada se não for imagem. */
function imageOf(diff: FileDiff, source: Parameters<typeof imageSides>[0]): ImageSides | undefined {
  return imageMimeByPath(diff.path)
    ? imageSides(source, diff.path, diff.old_path ?? undefined)
    : undefined;
}

function sameSides(a: ImageSides | undefined, b: ImageSides | undefined): boolean {
  const same = (x?: { rev: string; path: string }, y?: { rev: string; path: string }) =>
    x?.rev === y?.rev && x?.path === y?.path;
  return (!a && !b) || (!!a && !!b && same(a.before, b.before) && same(a.after, b.after));
}

export type DiffTab = 'diff' | 'file' | 'blame' | 'history';

/**
 * Diff embaixo do grafo: do arquivo selecionado no commit ou nas alterações
 * locais (com stage e descarte por trecho).
 */
@Component({
  selector: 'app-diff-panel',
  imports: [DiffView, BlameView, FileHistory, NgTemplateOutlet, ImageDiff],
  templateUrl: './diff-panel.html',
  styleUrl: './diff-panel.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    '(document:click)': 'lfsMenu.set(false)',
    '(document:keydown.escape)': 'lfsMenu.set(false)',
  },
})
export class DiffPanel {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  private readonly commit = inject(CommitData);
  private readonly lfsSupport = inject(LfsSupport);
  protected readonly store = inject(RepoStore);

  protected readonly split = signal(localStorage.getItem(MODE_KEY) === 'split');

  protected readonly tabs: { id: DiffTab; label: string }[] = [
    { id: 'diff', label: 'Diff' },
    { id: 'file', label: 'Arquivo' },
    { id: 'blame', label: 'Blame' },
    { id: 'history', label: 'Histórico' },
  ];
  protected readonly tab = signal<DiffTab>('diff');

  /** Arquivo (e commit) das abas além do diff. */
  protected readonly target = computed(() => {
    const commit = this.store.selectedCommit();
    if (commit) {
      const path = this.store.selectedCommitFile();
      return path ? { path, commit } : undefined;
    }
    const sel = this.store.selectedChange();
    return sel ? { path: sel.path, commit: undefined } : undefined;
  });

  /** Id do repositório, sem depender da troca do resumo a cada atualização do grafo. */
  private readonly openRepoId = computed(() => this.store.repo()?.id);

  private readonly working = resource({
    params: () => {
      const repo = this.openRepoId();
      const sel = this.store.selectedCommit() ? undefined : this.store.selectedChange();
      // Recarrega quando o status muda (o diff pode ter mudado junto); o
      // status só é trocado quando muda de fato.
      this.store.status();
      return repo !== undefined && sel ? { repo, ...sel } : undefined;
    },
    loader: ({ params }) => this.ipc.call('file_diff', params),
  });

  /** Diff local exibido: enquanto recarrega o mesmo arquivo, mantém o anterior em vez de sumir. */
  private readonly workingShown = linkedSignal<FileDiff | undefined, FileDiff | undefined>({
    source: () => (this.working.hasValue() ? this.working.value() : undefined),
    computation: (value, previous) => {
      if (value) return value;
      const sel = this.store.selectedChange();
      const prev = previous?.value;
      return this.working.isLoading() && prev && sel?.path === prev.path ? prev : undefined;
    },
  });

  protected readonly view = computed(() => {
    if (this.store.selectedCommit()) {
      const diff = this.commit.selectedDiff();
      const commit = this.store.selectedCommit()!;
      return diff
        ? {
            diff,
            mode: 'readonly' as const,
            note: '',
            image: imageOf(diff, { kind: 'commit', commit }),
          }
        : undefined;
    }
    const sel = this.store.selectedChange();
    const diff = this.workingShown();
    if (!sel || !diff) return undefined;
    return {
      diff,
      mode: sel.untracked
        ? ('readonly' as const)
        : sel.staged
          ? ('staged' as const)
          : ('unstaged' as const),
      note: sel.staged ? 'no stage' : 'fora do stage',
      image: imageOf(diff, {
        kind: sel.untracked ? 'untracked' : sel.staged ? 'staged' : 'unstaged',
      }),
    };
  });

  /** O arquivo casa com `filter=lfs` nos `.gitattributes` da árvore de trabalho. */
  private readonly lfsTracked = resource({
    params: () => {
      const repo = this.openRepoId();
      const path = this.target()?.path;
      return repo !== undefined && path ? { repo, path } : undefined;
    },
    loader: ({ params }) => this.ipc.call('lfs_file', params),
  });
  protected readonly isLfs = computed(() => this.lfsTracked.hasValue() && this.lfsTracked.value());
  protected readonly lfsActions = computed(() =>
    lfsActions(this.lfsSupport.installed(), this.isLfs()),
  );
  protected readonly lfsMenu = signal(false);

  protected toggleLfsMenu(event: Event): void {
    event.stopPropagation();
    this.lfsMenu.update((v) => !v);
  }

  protected lfsLabel(action: LfsAction): string {
    return action === 'pull' ? 'Baixar arquivos LFS' : 'Rastrear com LFS';
  }

  protected async lfs(action: LfsAction): Promise<void> {
    this.lfsMenu.set(false);
    const repo = this.openRepoId();
    const path = this.target()?.path;
    if (repo === undefined || !path) return;
    if (action === 'pull') {
      await this.store.run(() => this.ipc.call('lfs_pull', { repo }));
      return;
    }
    const pattern = await this.dialogs.prompt(
      'Rastrear com LFS',
      { label: 'Padrão (como no .gitattributes)', value: suggestLfsPattern(path) },
      'Rastrear',
    );
    if (!pattern) return;
    await this.store.run(() => this.ipc.call('lfs_track', { repo, pattern }));
    this.lfsTracked.reload();
  }

  /** Lados da imagem; só muda de identidade quando muda de fato, para não recarregar a imagem a cada status. */
  protected readonly image = computed(() => this.view()?.image, { equal: sameSides });

  protected readonly counts = computed(() => {
    const v = this.view();
    return v ? lineCounts(v.diff) : undefined;
  });

  protected readonly failed = computed(
    () => !this.store.selectedCommit() && !!this.store.selectedChange() && !!this.working.error(),
  );

  protected setSplit(on: boolean): void {
    this.split.set(on);
    localStorage.setItem(MODE_KEY, on ? 'split' : 'unified');
  }

  /** Abre `sha` no grafo, com o diff de `path` nele. */
  protected openCommit(sha: string, path: string): void {
    this.store.selectedChange.set(undefined);
    this.store.selectedCommitFile.set(path);
    this.tab.set('diff');
    void this.store.reveal(sha);
  }

  protected close(): void {
    if (this.store.selectedCommit()) this.store.selectedCommitFile.set(undefined);
    else this.store.selectedChange.set(undefined);
  }

  protected onHunk(req: HunkRequest): void {
    const sel = this.store.selectedChange();
    const repo = this.openRepoId();
    if (!sel || repo === undefined) return;
    void (async () => {
      if (
        req.action === 'discard' &&
        !(await this.dialogs.confirm(
          req.lines ? 'Descartar linhas?' : 'Descartar trecho?',
          (req.lines ? 'As linhas marcadas voltam' : 'As linhas deste trecho voltam') +
            ' ao estado do stage. Isso não pode ser desfeito.',
          'Descartar',
          true,
        ))
      ) {
        return;
      }
      const { index, header, action, lines } = req;
      await this.store.run(() =>
        lines
          ? this.ipc.call('apply_lines', { repo, path: sel.path, index, header, action, lines })
          : this.ipc.call('apply_hunk', { repo, path: sel.path, index, header, action }),
      );
    })();
  }
}
