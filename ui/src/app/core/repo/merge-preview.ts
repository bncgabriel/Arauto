import type { MergePreview } from '../ipc/bindings/MergePreview';
import type { RefInfo } from '../ipc/bindings/RefInfo';

const MAX_LISTED = 5;

/**
 * Arquivos que vão conflitar, só quando há certeza. Sem resposta (erro) ou
 * `unknown` (git antigo) não há aviso nenhum.
 */
export function warningFiles(p: MergePreview | undefined): string[] {
  return p && !p.unknown && !p.clean ? p.conflicts : [];
}

/** Linha do diálogo de merge: vazia quando não dá para saber. */
export function previewMessage(p: MergePreview | undefined): string {
  if (!p || p.unknown) return '';
  if (p.clean) return 'Sem conflitos.';
  const files = warningFiles(p);
  if (!files.length) return '';
  const shown = files.slice(0, MAX_LISTED).join(', ');
  const rest = files.length - MAX_LISTED;
  return `Vai conflitar em: ${shown}${rest > 0 ? ` e mais ${rest}` : ''}`;
}

/** Branch local a conferir contra o upstream. */
export interface RemoteCheck {
  branch: string;
  upstream: string;
  /** Muda quando o commit local ou o remoto muda. */
  key: string;
}

/**
 * Só branch divergida (com commits nos dois lados) pode conflitar ao
 * integrar o upstream: sem `ahead` é fast-forward, sem `behind` não há o que trazer.
 */
export function remoteChecks(refs: RefInfo[]): RemoteCheck[] {
  const remotes = new Map(refs.filter((r) => r.kind === 'remote').map((r) => [r.name, r.target]));
  return refs.flatMap((r) => {
    if (r.kind !== 'local' || !r.upstream || r.upstream_gone || !r.ahead || !r.behind) return [];
    const remote = remotes.get(r.upstream);
    if (remote === undefined) return [];
    return [{ branch: r.name, upstream: r.upstream, key: `${r.target}|${remote}` }];
  });
}
