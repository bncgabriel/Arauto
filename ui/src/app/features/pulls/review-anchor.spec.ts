import type { DiffLine } from '../../core/ipc/bindings/DiffLine';
import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { ReviewThread } from '../../core/ipc/bindings/ReviewThread';
import { anchorOf, annexFor, lineKey, orphanThreads, suggestionBlock } from './review-anchor';
import type { ReviewDraft } from '../../core/forge/pulls.store';

const ctx = (old_no: number, new_no: number, text = 'c'): DiffLine => ({
  kind: 'context',
  text,
  old_no,
  new_no,
});
const add = (new_no: number, text = 'a'): DiffLine => ({ kind: 'add', text, new_no });
const del = (old_no: number, text = 'd'): DiffLine => ({ kind: 'del', text, old_no });

// Dois hunks: o mesmo número de linha aparece nos dois lados e em hunks diferentes.
const file: FileDiff = {
  path: 'src/a.rs',
  binary: false,
  too_large: false,
  hunks: [
    { header: '@@ -1,3 +1,3 @@', lines: [ctx(1, 1), del(2, 'velha'), add(2, 'nova'), ctx(3, 3)] },
    { header: '@@ -10,2 +10,3 @@', lines: [ctx(10, 10), add(11, 'extra'), ctx(11, 12)] },
  ],
};

function thread(extra: Partial<ReviewThread> = {}): ReviewThread {
  return {
    id: 'T1',
    path: 'src/a.rs',
    side: 'right',
    line: 2,
    resolved: false,
    outdated: false,
    can_resolve: true,
    comments: [],
    ...extra,
  };
}

const draft = (extra: Partial<ReviewDraft> = {}): ReviewDraft => ({
  path: 'src/a.rs',
  line: 2,
  side: 'right',
  body: 'oi',
  ...extra,
});

describe('anchorOf', () => {
  it('linha adicionada fica no lado novo, removida no antigo, contexto no novo', () => {
    expect(anchorOf('p', add(5))).toEqual({ path: 'p', line: 5, side: 'right' });
    expect(anchorOf('p', del(7))).toEqual({ path: 'p', line: 7, side: 'left' });
    expect(anchorOf('p', ctx(3, 9))).toEqual({ path: 'p', line: 9, side: 'right' });
  });

  it('aviso de "sem newline" não é comentável', () => {
    expect(anchorOf('p', { kind: 'no_newline', text: '\\' })).toBeUndefined();
  });
});

describe('annexFor', () => {
  it('põe a conversa na linha certa de cada lado, mesmo com o mesmo número', () => {
    const left = thread({ id: 'L', side: 'left', line: 2 });
    const right = thread({ id: 'R', side: 'right', line: 2 });
    const { byLine } = annexFor(file, [left, right], []);
    expect(byLine.get(lineKey({ hunk: 0, line: 1 }))?.threads.map((t) => t.id)).toEqual(['L']);
    expect(byLine.get(lineKey({ hunk: 0, line: 2 }))?.threads.map((t) => t.id)).toEqual(['R']);
  });

  it('o mesmo número em outro hunk não se confunde', () => {
    const t = thread({ line: 11, side: 'right' });
    const { byLine } = annexFor(file, [t], []);
    // linha nova 11 é o `add(11)` do segundo hunk, não nada do primeiro
    expect([...byLine.keys()]).toEqual([lineKey({ hunk: 1, line: 1 })]);
  });

  it('contexto aceita a conversa pelo lado antigo ou pelo novo', () => {
    const viaLeft = thread({ id: 'A', side: 'left', line: 11 });
    const viaRight = thread({ id: 'B', side: 'right', line: 12 });
    const { byLine } = annexFor(file, [viaLeft, viaRight], []);
    expect(byLine.get(lineKey({ hunk: 1, line: 2 }))?.threads.map((t) => t.id)).toEqual(['A', 'B']);
  });

  it('desatualizada ou sem âncora vai para o bloco do arquivo, nunca some', () => {
    const outdated = thread({ id: 'O', outdated: true, line: undefined, original_line: 2 });
    const gone = thread({ id: 'G', line: 99 });
    const other = thread({ id: 'X', path: 'outro.rs' });
    const out = annexFor(file, [outdated, gone, other], []);
    expect(out.byLine.size).toBe(0);
    expect(out.orphans.map((t) => t.id)).toEqual(['O', 'G']);
  });

  it('conversa e rascunho na mesma linha: conversa primeiro', () => {
    const { byLine } = annexFor(file, [thread()], [draft(), draft({ path: 'outro.rs' })]);
    const here = byLine.get(lineKey({ hunk: 0, line: 2 }));
    expect(here?.threads).toHaveLength(1);
    expect(here?.drafts).toEqual([draft()]);
  });
});

describe('orphanThreads', () => {
  it('lista as conversas de arquivos que não estão no diff', () => {
    const t = [thread(), thread({ id: 'X', path: 'sumiu.rs' })];
    expect(orphanThreads([file], t).map((x) => x.id)).toEqual(['X']);
  });
});

describe('suggestionBlock', () => {
  it('abre um bloco suggestion com o texto da linha', () => {
    expect(suggestionBlock('let x = 1;')).toBe('```suggestion\nlet x = 1;\n```');
  });

  it('aceita linha vazia', () => {
    expect(suggestionBlock('')).toBe('```suggestion\n\n```');
  });

  it('usa uma cerca maior que a maior sequência de acentos graves do texto', () => {
    expect(suggestionBlock('a ``` b')).toBe('````suggestion\na ``` b\n````');
  });
});
