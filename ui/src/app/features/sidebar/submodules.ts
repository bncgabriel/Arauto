import type { Submodule } from '../../core/ipc/bindings/Submodule';

export type SubmoduleAction = 'open' | 'update' | 'init-update';

const STATE_LABEL: Record<Submodule['state'], string> = {
  up_to_date: 'Em dia',
  not_initialized: 'Não inicializado',
  commit_differs: 'Commit diferente',
  conflict: 'Em conflito',
};

/** Estado em português; a sujeira (alterações no submódulo) vem junto. */
export function submoduleLabel(s: Submodule): string {
  if (!s.dirty) return STATE_LABEL[s.state];
  return s.state === 'up_to_date' ? 'Com alterações' : `${STATE_LABEL[s.state]}, com alterações`;
}

/** Ações do menu do submódulo, conforme o estado. */
export function submoduleActions(s: Submodule): SubmoduleAction[] {
  switch (s.state) {
    case 'not_initialized':
      return ['init-update'];
    case 'conflict':
      return ['open'];
    default:
      return ['open', 'update'];
  }
}

/** Caminho absoluto do submódulo, com a barra que a raiz usa. */
export function submodulePath(root: string, path: string): string {
  const sep = root.includes('\\') && !root.includes('/') ? '\\' : '/';
  const base = root.replace(/[\\/]+$/, '');
  return `${base}${sep}${sep === '\\' ? path.replaceAll('/', '\\') : path}`;
}
