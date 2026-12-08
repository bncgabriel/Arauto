import { undoLabel } from './undo-label';

describe('undoLabel', () => {
  it('monta o rótulo com o nome da operação', () => {
    expect(undoLabel('Desfazer', 'Commit')).toBe('Desfazer commit');
    expect(undoLabel('Refazer', 'Trocar de branch')).toBe('Refazer troca de branch');
    expect(undoLabel('Desfazer', 'Outra Coisa')).toBe('Desfazer outra Coisa');
    expect(undoLabel('Desfazer', undefined)).toBe('Desfazer');
  });
});
