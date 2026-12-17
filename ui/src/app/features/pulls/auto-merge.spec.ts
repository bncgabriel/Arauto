import type { PullView } from '../../core/ipc/bindings/PullView';
import type { PullRequest } from '../../core/ipc/bindings/PullRequest';
import { autoMergeView } from './auto-merge';

function detail(
  pr: Partial<PullRequest> = {},
  mergeableState = 'blocked',
): Pick<PullView, 'pr' | 'mergeable_state'> {
  return {
    pr: {
      number: 1,
      title: 't',
      author: 'ana',
      head: 'feat/x',
      base: 'main',
      same_repo: true,
      draft: false,
      state: 'open',
      url: 'https://github.com/o/r/pull/1',
      updated_at: '2026-12-05T10:00:00Z',
      requested_reviewers: [],
      ...pr,
    },
    mergeable_state: mergeableState,
  };
}

describe('merge automático na tela do PR', () => {
  it('sem detalhe, não mostra nada', () => {
    expect(autoMergeView(undefined, true)).toEqual({ show: false, on: false, text: '' });
  });

  it('PR aberto e bloqueado por checks oferece ligar', () => {
    expect(autoMergeView(detail(), true)).toEqual({ show: true, on: false, text: '' });
  });

  it('esconde quando o provedor não tem o recurso', () => {
    expect(autoMergeView(detail(), false).show).toBe(false);
  });

  it('esconde em rascunho sem auto-merge', () => {
    expect(autoMergeView(detail({ draft: true }), true).show).toBe(false);
  });

  it('esconde quando já está pronto para merge (o botão de merge é a ação certa)', () => {
    expect(autoMergeView(detail({}, 'clean'), true).show).toBe(false);
  });

  it('ligado: mostra quem ligou e o método, para desligar', () => {
    const v = autoMergeView(detail({ auto_merge: { enabled_by: 'bia', method: 'squash' } }), true);
    expect(v).toEqual({ show: true, on: true, text: 'Merge automático ligado por bia (squash)' });
  });

  it('ligado sem login (conta apagada): sem "por"', () => {
    const v = autoMergeView(detail({ auto_merge: { enabled_by: '', method: 'rebase' } }), true);
    expect(v.text).toBe('Merge automático ligado (rebase)');
  });

  it('ligado continua visível em rascunho, sem a capacidade ou com checks verdes', () => {
    const on = { auto_merge: { enabled_by: 'bia', method: 'merge' as const } };
    expect(autoMergeView(detail({ ...on, draft: true }), false).on).toBe(true);
    expect(autoMergeView(detail(on, 'clean'), false).on).toBe(true);
    expect(autoMergeView(detail(on), true).text).toContain('merge commit');
  });

  it('PR fechado ou já mesclado não mostra nada, nem ligado', () => {
    const on = { auto_merge: { enabled_by: 'bia', method: 'squash' as const } };
    expect(autoMergeView(detail({ state: 'merged', ...on }), true).show).toBe(false);
    expect(autoMergeView(detail({ state: 'closed' }), true).show).toBe(false);
  });
});
