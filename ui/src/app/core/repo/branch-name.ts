import type { RefInfo } from '../ipc/bindings/RefInfo';

/** Caracteres e sequências que o git não aceita em nomes de branch. */
const INVALID = /[\s~^:?*[\\]|\.\.|@\{|\/\/|^\/|\/$|\.lock$|^-|\.$/;

/** Motivo para recusar o nome, ou vazio se ele serve. */
export function branchNameError(name: string, refs: readonly RefInfo[]): string {
  const n = name.trim();
  if (!n) return '';
  if (INVALID.test(n)) return 'Nome inválido para o git (espaços, "..", "~", ":" e afins).';
  if (refs.some((r) => r.kind === 'local' && r.name === n)) {
    return 'Já existe uma branch local com esse nome.';
  }
  return '';
}

/**
 * Ponto de partida sugerido para uma branch nova: a principal do remoto
 * (`origin/main`, `origin/master`), senão a branch atual.
 */
export function defaultStart(refs: readonly RefInfo[], remote = 'origin'): string {
  for (const b of ['main', 'master', 'develop']) {
    const name = `${remote}/${b}`;
    if (refs.some((r) => r.kind === 'remote' && r.name === name)) return name;
  }
  return refs.find((r) => r.is_head)?.name ?? 'HEAD';
}
