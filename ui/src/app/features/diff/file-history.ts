import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  linkedSignal,
  output,
  resource,
} from '@angular/core';

import type { FileCommit } from '../../core/ipc/bindings/FileCommit';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { relativeTime } from '../../core/ui/format';
import { DiffView } from './diff-view';

const LIMIT = 500;

/** Commits que mexeram no arquivo (seguindo renomeações) e o diff de cada um. */
@Component({
  selector: 'app-file-history',
  imports: [DiffView],
  templateUrl: './file-history.html',
  styleUrl: './file-history.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class FileHistory {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  readonly path = input.required<string>();
  /** Commit aberto no grafo, para começar por ele. */
  readonly commit = input<string>();
  readonly split = input(false);
  /** Pediu para ver o commit no grafo. */
  readonly open = output<FileCommit>();

  protected readonly limit = LIMIT;

  protected readonly history = resource({
    params: () => {
      const repo = this.store.repo()?.id;
      return repo === undefined ? undefined : { repo, path: this.path(), limit: LIMIT };
    },
    loader: ({ params }) => this.ipc.call('file_history', params),
  });

  protected readonly commits = computed(() =>
    this.history.hasValue() ? this.history.value() : [],
  );

  protected readonly selected = linkedSignal<FileCommit[], FileCommit | undefined>({
    source: () => this.commits(),
    computation: (list) => list.find((c) => c.sha === this.commit()) ?? list[0],
  });

  protected readonly diff = resource({
    params: () => {
      const repo = this.store.repo()?.id;
      const c = this.selected();
      return repo === undefined || !c ? undefined : { repo, commit: c.sha, path: c.path };
    },
    loader: ({ params }) => this.ipc.call('commit_file_diff', params),
  });

  protected when(c: FileCommit): string {
    return relativeTime(c.time);
  }
}
