import type { DiffLine } from '../../core/ipc/bindings/DiffLine';
import type { DiffSide } from '../../core/ipc/bindings/DiffSide';
import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { ReviewDraft } from '../../core/forge/pulls.store';
import type { ReviewThread } from '../../core/ipc/bindings/ReviewThread';

/** Onde um comentário se apoia no diff do PR. */
export interface LineAnchor {
  path: string;
  line: number;
  side: DiffSide;
}

/** Posição de uma linha dentro do diff de um arquivo (índices em `hunks` e `lines`). */
export interface LineRef {
  hunk: number;
  line: number;
}

/** O que aparece embaixo de uma linha: conversas do GitHub e rascunhos. */
export interface LineAnnex {
  threads: ReviewThread[];
  drafts: ReviewDraft[];
}

export interface FileAnnex {
  byLine: Map<string, LineAnnex>;
  /** Conversas do arquivo sem linha no diff (desatualizadas ou sem âncora). */
  orphans: ReviewThread[];
}

/**
 * Âncora de uma linha do diff: adicionada e de contexto no lado novo,
 * removida no antigo. O aviso "sem newline" não aceita comentário.
 */
export function anchorOf(path: string, l: DiffLine): LineAnchor | undefined {
  if (l.kind === 'del' && l.old_no !== undefined) return { path, line: l.old_no, side: 'left' };
  if ((l.kind === 'add' || l.kind === 'context') && l.new_no !== undefined) {
    return { path, line: l.new_no, side: 'right' };
  }
  return undefined;
}

export function lineKey(r: LineRef): string {
  return `${r.hunk}:${r.line}`;
}

const sideKey = (side: DiffSide, line: number) => `${side}:${line}`;

/** Linhas do diff por lado e número. Contexto vale nos dois lados. */
function indexFile(file: FileDiff): Map<string, LineRef> {
  const index = new Map<string, LineRef>();
  file.hunks.forEach((h, hunk) =>
    h.lines.forEach((l, line) => {
      const ref = { hunk, line };
      if (l.kind !== 'del' && l.new_no !== undefined) index.set(sideKey('right', l.new_no), ref);
      if (l.kind !== 'add' && l.old_no !== undefined) index.set(sideKey('left', l.old_no), ref);
    }),
  );
  return index;
}

/** Agrupa conversas e rascunhos de um arquivo pela linha onde aparecem. */
export function annexFor(
  file: FileDiff,
  threads: readonly ReviewThread[],
  drafts: readonly ReviewDraft[],
): FileAnnex {
  const index = indexFile(file);
  const byLine = new Map<string, LineAnnex>();
  const orphans: ReviewThread[] = [];
  const slot = (ref: LineRef): LineAnnex => {
    const key = lineKey(ref);
    let s = byLine.get(key);
    if (!s) byLine.set(key, (s = { threads: [], drafts: [] }));
    return s;
  };
  for (const t of threads) {
    if (t.path !== file.path) continue;
    const ref =
      !t.outdated && t.line !== undefined ? index.get(sideKey(t.side, t.line)) : undefined;
    if (ref) slot(ref).threads.push(t);
    else orphans.push(t);
  }
  for (const d of drafts) {
    if (d.path !== file.path) continue;
    const ref = index.get(sideKey(d.side, d.line));
    if (ref) slot(ref).drafts.push(d);
  }
  return { byLine, orphans };
}

/** Conversas de arquivos que nem estão no diff carregado. */
export function orphanThreads(
  files: readonly FileDiff[],
  threads: readonly ReviewThread[],
): ReviewThread[] {
  const paths = new Set(files.map((f) => f.path));
  return threads.filter((t) => !paths.has(t.path));
}

/** Bloco que o GitHub entende como "sugerir alteração", com o texto atual da linha. */
export function suggestionBlock(text: string): string {
  const longest = Math.max(0, ...[...text.matchAll(/`+/g)].map((m) => m[0].length));
  const fence = '`'.repeat(Math.max(3, longest + 1));
  return `${fence}suggestion\n${text}\n${fence}`;
}
