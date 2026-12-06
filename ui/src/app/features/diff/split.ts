import type { DiffLine } from '../../core/ipc/bindings/DiffLine';

/** Linha do diff dividido: versão antiga à esquerda, nova à direita. */
export interface SplitRow {
  left?: DiffLine;
  right?: DiffLine;
}

/**
 * Pareia as linhas de um hunk para o modo dividido. Contexto aparece dos dois
 * lados; um bloco de remoções seguido de adições é pareado linha a linha, e o
 * lado mais curto fica vazio. O aviso "sem newline no fim" acompanha o lado da
 * linha a que se refere.
 */
export function splitLines(lines: readonly DiffLine[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let dels: DiffLine[] = [];
  let adds: DiffLine[] = [];
  const flush = () => {
    for (let i = 0; i < Math.max(dels.length, adds.length); i++) {
      rows.push({ left: dels[i], right: adds[i] });
    }
    dels = [];
    adds = [];
  };
  let last: DiffLine['kind'] = 'context';
  for (const line of lines) {
    switch (line.kind) {
      case 'del':
        if (adds.length) flush();
        dels.push(line);
        break;
      case 'add':
        adds.push(line);
        break;
      case 'no_newline':
        if (last === 'del') dels.push(line);
        else if (last === 'add') adds.push(line);
        else {
          flush();
          rows.push({ left: line, right: line });
        }
        continue;
      default:
        flush();
        rows.push({ left: line, right: line });
    }
    last = line.kind;
  }
  flush();
  return rows;
}
