import type { Submodule } from '../../core/ipc/bindings/Submodule';
import { submoduleActions, submoduleLabel, submodulePath } from './submodules';

const sub = (over: Partial<Submodule> = {}): Submodule => ({
  path: 'libs/linear',
  sha: 'a'.repeat(40),
  state: 'up_to_date',
  dirty: false,
  ...over,
});

describe('submoduleLabel', () => {
  it('descreve cada estado em português', () => {
    expect(submoduleLabel(sub())).toBe('Em dia');
    expect(submoduleLabel(sub({ state: 'not_initialized' }))).toBe('Não inicializado');
    expect(submoduleLabel(sub({ state: 'commit_differs' }))).toBe('Commit diferente');
    expect(submoduleLabel(sub({ state: 'conflict' }))).toBe('Em conflito');
  });

  it('acrescenta a sujeira', () => {
    expect(submoduleLabel(sub({ dirty: true }))).toBe('Com alterações');
    expect(submoduleLabel(sub({ state: 'commit_differs', dirty: true }))).toBe(
      'Commit diferente, com alterações',
    );
  });
});

describe('submoduleActions', () => {
  it('não inicializado só inicializa e atualiza', () => {
    expect(submoduleActions(sub({ state: 'not_initialized' }))).toEqual(['init-update']);
  });

  it('inicializado abre e atualiza', () => {
    expect(submoduleActions(sub())).toEqual(['open', 'update']);
    expect(submoduleActions(sub({ state: 'commit_differs' }))).toEqual(['open', 'update']);
  });

  it('em conflito só abre', () => {
    expect(submoduleActions(sub({ state: 'conflict' }))).toEqual(['open']);
  });
});

describe('submodulePath', () => {
  it('junta a raiz e o caminho com a barra do sistema', () => {
    expect(submodulePath('/home/a/repo', 'libs/linear')).toBe('/home/a/repo/libs/linear');
    expect(submodulePath('/home/a/repo/', 'libs/linear')).toBe('/home/a/repo/libs/linear');
    expect(submodulePath('C:\\Users\\a\\repo', 'libs/linear')).toBe(
      'C:\\Users\\a\\repo\\libs\\linear',
    );
  });
});
