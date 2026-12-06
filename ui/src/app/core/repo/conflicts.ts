/** Trecho comum do arquivo ou um conflito entre as duas versões. */
export type ConflictChunk =
  | { kind: 'text'; lines: string[] }
  | {
      kind: 'conflict';
      ours: string[];
      theirs: string[];
      /** Versão de base, quando o git grava no estilo diff3/zdiff3. */
      base?: string[];
      oursLabel: string;
      theirsLabel: string;
    };

export interface ParsedConflicts {
  chunks: ConflictChunk[];
  /** O arquivo termina com quebra de linha. */
  finalNewline: boolean;
}

/** Como um conflito foi resolvido. */
export type Resolution =
  { choice: 'ours' | 'theirs' | 'both' } | { choice: 'custom'; text: string };

const marker = (line: string, m: string) => {
  const l = line.endsWith('\r') ? line.slice(0, -1) : line;
  return l === m || l.startsWith(m + ' ');
};
const label = (line: string, m: string) => line.slice(m.length).trim();

/**
 * Lê os marcadores `<<<<<<<`, `|||||||`, `=======` e `>>>>>>>`. Marcador sem
 * par fica como texto comum, para não perder conteúdo.
 */
export function parseConflicts(text: string): ParsedConflicts {
  const finalNewline = text.endsWith('\n');
  const lines = (finalNewline ? text.slice(0, -1) : text).split('\n');
  const chunks: ConflictChunk[] = [];
  let plain: string[] = [];
  const flush = () => {
    if (plain.length) chunks.push({ kind: 'text', lines: plain });
    plain = [];
  };
  let i = 0;
  while (i < lines.length) {
    if (!marker(lines[i], '<<<<<<<')) {
      plain.push(lines[i++]);
      continue;
    }
    // Procura o fim; sem ele, é texto.
    const start = i;
    const ours: string[] = [];
    const theirs: string[] = [];
    let base: string[] | undefined;
    let part: 'ours' | 'base' | 'theirs' = 'ours';
    let end = -1;
    for (let j = i + 1; j < lines.length; j++) {
      const l = lines[j];
      if (part === 'ours' && marker(l, '|||||||')) {
        part = 'base';
        base = [];
      } else if (part !== 'theirs' && marker(l, '=======')) {
        part = 'theirs';
      } else if (part === 'theirs' && marker(l, '>>>>>>>')) {
        end = j;
        break;
      } else if (part === 'ours') ours.push(l);
      else if (part === 'base') base?.push(l);
      else theirs.push(l);
    }
    if (end < 0) {
      plain.push(...lines.slice(start));
      break;
    }
    flush();
    chunks.push({
      kind: 'conflict',
      ours,
      theirs,
      base,
      oursLabel: label(lines[start], '<<<<<<<'),
      theirsLabel: label(lines[end], '>>>>>>>'),
    });
    i = end + 1;
  }
  flush();
  return { chunks, finalNewline };
}

/** Linhas que a resolução põe no lugar do conflito. */
export function resolvedLines(
  chunk: Extract<ConflictChunk, { kind: 'conflict' }>,
  r: Resolution,
): string[] {
  switch (r.choice) {
    case 'ours':
      return chunk.ours;
    case 'theirs':
      return chunk.theirs;
    case 'both':
      return [...chunk.ours, ...chunk.theirs];
    case 'custom':
      return r.text === '' ? [] : r.text.replace(/\n$/, '').split('\n');
  }
}

/** Arquivo final, ou `undefined` se algum conflito ainda não foi resolvido. */
export function composeResolved(
  parsed: ParsedConflicts,
  resolutions: ReadonlyMap<number, Resolution>,
): string | undefined {
  const out: string[] = [];
  let n = 0;
  for (const c of parsed.chunks) {
    if (c.kind === 'text') {
      out.push(...c.lines);
      continue;
    }
    const r = resolutions.get(n++);
    if (!r) return undefined;
    out.push(...resolvedLines(c, r));
  }
  const text = out.join('\n');
  return parsed.finalNewline ? `${text}\n` : text;
}
