import type { DiffLine } from '../../core/ipc/bindings/DiffLine';
import { splitLines } from './split';

const ctx = (n: number, text = 'c'): DiffLine => ({ kind: 'context', text, old_no: n, new_no: n });
const del = (n: number, text = '-'): DiffLine => ({ kind: 'del', text, old_no: n });
const add = (n: number, text = '+'): DiffLine => ({ kind: 'add', text, new_no: n });

describe('splitLines', () => {
  it('mostra contexto dos dois lados', () => {
    const c = ctx(1);
    expect(splitLines([c])).toEqual([{ left: c, right: c }]);
  });

  it('pareia remoções com as adições seguintes e deixa vazio o lado curto', () => {
    const lines = [ctx(1), del(2, 'a'), del(3, 'b'), add(2, 'x'), ctx(4)];
    const rows = splitLines(lines);
    expect(rows.map((r) => [r.left?.text, r.right?.text])).toEqual([
      ['c', 'c'],
      ['a', 'x'],
      ['b', undefined],
      ['c', 'c'],
    ]);
  });

  it('adições sem remoção ficam só à direita', () => {
    const rows = splitLines([add(1), add(2)]);
    expect(rows.every((r) => !r.left && r.right)).toBe(true);
  });

  it('não junta adições com remoções que vêm depois', () => {
    const rows = splitLines([add(1, 'x'), del(1, 'a')]);
    expect(rows.map((r) => [r.left?.text, r.right?.text])).toEqual([
      [undefined, 'x'],
      ['a', undefined],
    ]);
  });

  it('o aviso de fim sem newline acompanha o lado certo', () => {
    const nl: DiffLine = { kind: 'no_newline', text: 'Sem newline' };
    const rows = splitLines([del(1, 'a'), nl, add(1, 'b')]);
    expect(rows.map((r) => [r.left?.text, r.right?.text])).toEqual([
      ['a', 'b'],
      ['Sem newline', undefined],
    ]);
  });
});
