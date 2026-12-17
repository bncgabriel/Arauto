import type { CiState } from '../ipc/bindings/CiState';
import type { PrHead } from '../ipc/bindings/PrHead';

/** Intervalo mínimo entre duas cargas do mesmo repositório. */
export const MIN_REFRESH_MS = 20_000;
/** De quanto em quanto tempo reconsulta enquanto algum CI está pendente. */
export const PENDING_POLL_MS = 60_000;

/** Vários estados num só: falha > pendente > sucesso > nenhum. */
export function mergeCi(states: readonly CiState[]): CiState {
  if (states.includes('failure')) return 'failure';
  if (states.includes('pending')) return 'pending';
  return states.includes('success') ? 'success' : 'none';
}

/** PRs agrupados pelo commit de topo. */
export function headsBySha(heads: readonly PrHead[]): ReadonlyMap<string, PrHead[]> {
  const map = new Map<string, PrHead[]>();
  for (const h of heads) {
    const list = map.get(h.head_sha);
    if (list) list.push(h);
    else map.set(h.head_sha, [h]);
  }
  return map;
}

export interface Badge {
  label: string;
  ci: CiState;
  title: string;
  aria: string;
}

const CI_TEXT: Record<CiState, string> = {
  success: 'CI passou',
  failure: 'CI falhou',
  pending: 'CI em andamento',
  none: 'sem CI',
};

/** Texto e estado do selo de um PR. */
export function badgeOf(head: PrHead): Badge {
  const who = head.draft ? `PR #${head.number} (rascunho) aberto` : `PR #${head.number} aberto`;
  const text = `${who}, ${CI_TEXT[head.ci_state]}`;
  return { label: `#${head.number}`, ci: head.ci_state, title: text, aria: text };
}

/**
 * Daqui a quantos ms carregar: 0 agora, `undefined` não carrega (janela
 * escondida). Um repositório novo ignora o limite de frequência.
 */
export function refreshDelay(o: {
  lastAt: number | undefined;
  sameRepo: boolean;
  now: number;
  hidden: boolean;
}): number | undefined {
  if (o.hidden) return undefined;
  if (!o.sameRepo || o.lastAt === undefined) return 0;
  return Math.max(0, o.lastAt + MIN_REFRESH_MS - o.now);
}

/** Algum selo ainda espera o CI. */
export function hasPending(heads: readonly PrHead[]): boolean {
  return heads.some((h) => h.ci_state === 'pending');
}
