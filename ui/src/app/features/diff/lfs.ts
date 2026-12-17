export type LfsAction = 'pull' | 'track';

/** Padrão sugerido para rastrear `path`: a extensão (`*.psd`) ou, sem ela, o próprio caminho. */
export function suggestLfsPattern(path: string): string {
  const name = path.split('/').pop() ?? path;
  const dot = name.lastIndexOf('.');
  return dot > 0 && dot < name.length - 1 ? `*${name.slice(dot)}` : path;
}

/** Ações de LFS do arquivo; sem o LFS instalado não há nenhuma (o selo continua). */
export function lfsActions(installed: boolean, tracked: boolean): LfsAction[] {
  if (!installed) return [];
  return tracked ? ['pull'] : ['pull', 'track'];
}
