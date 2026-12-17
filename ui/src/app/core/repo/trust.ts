/** Repositório aberto sem confiança: hooks e filtros ficam desligados. */
export function isRestricted(repo: { trusted: boolean } | undefined): boolean {
  return !!repo && !repo.trusted;
}

/** Caminho da lista de confiança dividido em nome e pasta de cima. */
export function trustedEntry(path: string): { name: string; parent: string } {
  const trimmed = path.length > 1 ? path.replace(/[\\/]+$/, '') : path;
  const cut = Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'));
  if (cut <= 0) return { name: trimmed, parent: '' };
  return { name: trimmed.slice(cut + 1), parent: trimmed.slice(0, cut) };
}
