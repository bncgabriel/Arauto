import {
  ChangeDetectionStrategy,
  Component,
  computed,
  input,
  linkedSignal,
  output,
  type TemplateRef,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';

import type { DiffLine } from '../../core/ipc/bindings/DiffLine';
import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { HunkAction } from '../../core/ipc/bindings/HunkAction';
import { splitLines } from './split';

/** Posição de uma linha no diff (índices em `hunks` e `lines`). */
export interface LineSlot {
  hunk: number;
  line: number;
}

export interface HunkRequest {
  index: number;
  header: string;
  action: HunkAction;
  /** Só estas linhas (índices em `hunk.lines`); sem elas, o trecho todo. */
  lines?: number[];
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
  imports: [NgTemplateOutlet],
})
export class DiffView {
  readonly diff = input.required<FileDiff>();
  readonly mode = input<'unstaged' | 'staged' | 'readonly'>('readonly');
  readonly split = input(false);
  readonly hunk = output<HunkRequest>();
  /** Número da linha vira botão (revisão de PR); só no modo unificado. */
  readonly anchors = input(false);
  /** Conteúdo extra embaixo de cada linha (conversas e rascunhos do PR). */
  readonly annex = input<TemplateRef<{ $implicit: LineSlot }>>();
  readonly anchor = output<LineSlot>();

  /** Linhas pareadas de cada hunk, calculadas só no modo dividido. */
  protected readonly splitHunks = computed(() =>
    this.split() ? this.diff().hunks.map((h) => splitLines(h.lines)) : [],
  );

  /** Linhas marcadas por trecho; limpa quando o diff muda. */
  protected readonly picked = linkedSignal<FileDiff, Map<number, Set<number>>>({
    source: () => this.diff(),
    computation: () => new Map(),
  });

  /** Dá para marcar linhas (alterações locais, no modo unificado). */
  protected readonly selectable = computed(() => this.mode() !== 'readonly' && !this.split());

  /** A linha aceita âncora de comentário. */
  protected anchorable(l: DiffLine): boolean {
    return this.anchors() && !this.split() && l.kind !== 'no_newline';
  }

  protected isPicked(hunk: number, line: number): boolean {
    return this.picked().get(hunk)?.has(line) ?? false;
  }

  protected pickedCount(hunk: number): number {
    return this.picked().get(hunk)?.size ?? 0;
  }

  protected toggle(hunk: number, line: number): void {
    this.picked.update((m) => {
      const next = new Map(m);
      const set = new Set(next.get(hunk));
      if (set.has(line)) set.delete(line);
      else set.add(line);
      next.set(hunk, set);
      return next;
    });
  }

  protected sign(kind: string): string {
    return kind === 'add' ? '+' : kind === 'del' ? '−' : '';
  }

  protected act(index: number, header: string, action: HunkAction): void {
    const lines = [...(this.picked().get(index) ?? [])].sort((a, b) => a - b);
    this.hunk.emit(lines.length ? { index, header, action, lines } : { index, header, action });
  }
}
