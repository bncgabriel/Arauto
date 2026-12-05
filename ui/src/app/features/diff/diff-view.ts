import { ChangeDetectionStrategy, Component, input, output } from '@angular/core';

import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { HunkAction } from '../../core/ipc/bindings/HunkAction';

export interface HunkRequest {
  index: number;
  header: string;
  action: HunkAction;
}

/**
 * Diff de um arquivo. `mode` define os botões por hunk: alterações fora do
 * stage (stage, descartar), no stage (unstage) ou só leitura.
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
  readonly hunk = output<HunkRequest>();

  protected act(index: number, header: string, action: HunkAction): void {
    this.hunk.emit({ index, header, action });
  }
}
