import { ChangeDetectionStrategy, Component, computed, input, output } from '@angular/core';

import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { HunkAction } from '../../core/ipc/bindings/HunkAction';
import { splitLines } from './split';

export interface HunkRequest {
  index: number;
  header: string;
  action: HunkAction;
}

/**
 * Diff de um arquivo. `mode` define os botões por hunk: alterações fora do
 * stage (stage, descartar), no stage (unstage) ou só leitura. `split` mostra
 * a versão antiga e a nova lado a lado.
 */
@Component({
  selector: 'app-diff-view',
  templateUrl: './diff-view.html',
  styleUrl: './diff-view.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DiffView {
  readonly diff = input.required<FileDiff>();
  readonly mode = input<'unstaged' | 'staged' | 'readonly'>('readonly');
  readonly split = input(false);
  readonly hunk = output<HunkRequest>();

  /** Linhas pareadas de cada hunk, calculadas só no modo dividido. */
  protected readonly splitHunks = computed(() =>
    this.split() ? this.diff().hunks.map((h) => splitLines(h.lines)) : [],
  );

  protected sign(kind: string): string {
    return kind === 'add' ? '+' : kind === 'del' ? '−' : '';
  }

  protected act(index: number, header: string, action: HunkAction): void {
    this.hunk.emit({ index, header, action });
  }
}
