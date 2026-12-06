import { composeResolved, parseConflicts } from './conflicts';

const FILE = [
  'a',
  '<<<<<<< HEAD',
  'nossa',
  '=======',
  'deles',
  '>>>>>>> main',
  'b',
  '<<<<<<< HEAD',
  'x',
  '||||||| base',
  'y',
  '=======',
  'z',
  '>>>>>>> main',
  '',
].join('\n');

describe('conflitos', () => {
  it('separa texto comum e conflitos, com rótulos e base', () => {
    const p = parseConflicts(FILE);
    expect(p.finalNewline).toBe(true);
    expect(p.chunks.map((c) => c.kind)).toEqual(['text', 'conflict', 'text', 'conflict']);
    const c = p.chunks[1];
    if (c.kind !== 'conflict') throw new Error();
    expect([c.ours, c.theirs, c.oursLabel, c.theirsLabel]).toEqual([
      ['nossa'],
      ['deles'],
      'HEAD',
      'main',
    ]);
    const d = p.chunks[3];
    if (d.kind !== 'conflict') throw new Error();
    expect(d.base).toEqual(['y']);
  });

  it('monta o arquivo só com tudo resolvido', () => {
    const p = parseConflicts(FILE);
    const r = new Map([[0, { choice: 'both' as const }]]);
    expect(composeResolved(p, r)).toBeUndefined();
    r.set(1, { choice: 'custom', text: 'novo\n' } as never);
    expect(composeResolved(p, r)).toBe('a\nnossa\ndeles\nb\nnovo\n');
  });

  it('marcador sem fim fica como texto e CRLF é aceito', () => {
    expect(parseConflicts('a\n<<<<<<< HEAD\nb').chunks).toEqual([
      { kind: 'text', lines: ['a', '<<<<<<< HEAD', 'b'] },
    ]);
    const p = parseConflicts('<<<<<<< HEAD\r\nx\r\n=======\r\ny\r\n>>>>>>> m\r\n');
    expect(p.chunks[0].kind).toBe('conflict');
    expect(composeResolved(p, new Map([[0, { choice: 'theirs' as const }]]))).toBe('y\r\n');
  });
});
