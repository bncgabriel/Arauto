import type { CiState } from '../ipc/bindings/CiState';
import type { PrHead } from '../ipc/bindings/PrHead';
import { badgeOf, hasPending, headsBySha, mergeCi, refreshDelay } from './pr-heads';

const head = (number: number, sha: string, ci: CiState = 'success', draft = false): PrHead => ({
  number,
  head_sha: sha,
  url: `https://github.com/o/r/pull/${number}`,
  draft,
  ci_state: ci,
});

describe('estado do CI de vários PRs', () => {
  it('falha vence pendente, que vence sucesso', () => {
    expect(mergeCi(['success', 'pending', 'failure'])).toBe('failure');
    expect(mergeCi(['success', 'pending'])).toBe('pending');
    expect(mergeCi(['success', 'success'])).toBe('success');
    expect(mergeCi(['none', 'success'])).toBe('success');
    expect(mergeCi(['none', 'pending'])).toBe('pending');
    expect(mergeCi(['none'])).toBe('none');
    expect(mergeCi([])).toBe('none');
  });
});

describe('selos por commit', () => {
  it('agrupa os PRs que apontam para o mesmo commit, na ordem recebida', () => {
    const map = headsBySha([head(1, 'a'), head(2, 'b'), head(3, 'a')]);
    expect(map.get('a')?.map((h) => h.number)).toEqual([1, 3]);
    expect(map.get('b')?.map((h) => h.number)).toEqual([2]);
    expect(map.get('c')).toBeUndefined();
  });

  it('escreve o número e descreve o CI em português', () => {
    expect(badgeOf(head(123, 'a', 'success'))).toEqual({
      label: '#123',
      ci: 'success',
      title: 'PR #123 aberto, CI passou',
      aria: 'PR #123 aberto, CI passou',
    });
    expect(badgeOf(head(5, 'a', 'failure')).title).toBe('PR #5 aberto, CI falhou');
    expect(badgeOf(head(5, 'a', 'pending')).title).toBe('PR #5 aberto, CI em andamento');
    expect(badgeOf(head(5, 'a', 'none')).title).toBe('PR #5 aberto, sem CI');
    expect(badgeOf(head(5, 'a', 'success', true)).title).toBe('PR #5 (rascunho) aberto, CI passou');
  });

  it('sabe quando ainda há CI pendente', () => {
    expect(hasPending([head(1, 'a', 'success'), head(2, 'b', 'pending')])).toBe(true);
    expect(hasPending([head(1, 'a', 'failure')])).toBe(false);
    expect(hasPending([])).toBe(false);
  });
});

describe('limite de frequência da carga', () => {
  const base = { sameRepo: true, hidden: false };
  it('a primeira carga é na hora', () => {
    expect(refreshDelay({ ...base, lastAt: undefined, now: 1000 })).toBe(0);
  });
  it('dentro da janela de 20 s adia o que falta', () => {
    expect(refreshDelay({ ...base, lastAt: 1000, now: 6000 })).toBe(15_000);
  });
  it('passada a janela carrega na hora', () => {
    expect(refreshDelay({ ...base, lastAt: 1000, now: 21_000 })).toBe(0);
    expect(refreshDelay({ ...base, lastAt: 1000, now: 90_000 })).toBe(0);
  });
  it('repositório novo ignora o limite', () => {
    expect(refreshDelay({ ...base, sameRepo: false, lastAt: 1000, now: 2000 })).toBe(0);
  });
  it('janela escondida não carrega', () => {
    expect(refreshDelay({ ...base, hidden: true, lastAt: undefined, now: 1000 })).toBeUndefined();
  });
});
