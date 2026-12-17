import type { GraphFilter } from '../ipc/bindings/GraphFilter';

const KEY_PREFIX = 'arauto.graphFilter:';

export function emptyGraphFilter(): GraphFilter {
  return { hidden: [], isolated: [] };
}

/** Há alguma branch escondida ou isolada? */
export function isFilterActive(filter: GraphFilter): boolean {
  return filter.hidden.length > 0 || filter.isolated.length > 0;
}

/** Chave do `localStorage` do filtro de um repositório. */
export function graphFilterKey(path: string): string {
  return KEY_PREFIX + path;
}

export function serializeGraphFilter(filter: GraphFilter): string {
  return JSON.stringify({ hidden: filter.hidden, isolated: filter.isolated });
}

const names = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];

/** Lê um filtro guardado; qualquer coisa que não seja um filtro vira vazio. */
export function parseGraphFilter(raw: string | null): GraphFilter {
  if (!raw) return emptyGraphFilter();
  try {
    const v: unknown = JSON.parse(raw);
    if (!v || typeof v !== 'object' || Array.isArray(v)) return emptyGraphFilter();
    const { hidden, isolated } = v as { hidden?: unknown; isolated?: unknown };
    return { hidden: names(hidden), isolated: names(isolated) };
  } catch {
    return emptyGraphFilter();
  }
}

export function loadGraphFilter(storage: Pick<Storage, 'getItem'>, path: string): GraphFilter {
  try {
    return parseGraphFilter(storage.getItem(graphFilterKey(path)));
  } catch {
    return emptyGraphFilter();
  }
}

/** Guarda o filtro do repositório; filtro vazio apaga a chave. */
export function saveGraphFilter(
  storage: Pick<Storage, 'setItem' | 'removeItem'>,
  path: string,
  filter: GraphFilter,
): void {
  try {
    if (isFilterActive(filter)) storage.setItem(graphFilterKey(path), serializeGraphFilter(filter));
    else storage.removeItem(graphFilterKey(path));
  } catch {
    // Sem armazenamento: o filtro vale só nesta sessão.
  }
}

/** A branch aparece no grafo com este filtro? */
export function isVisible(filter: GraphFilter, name: string): boolean {
  return filter.isolated.length > 0
    ? filter.isolated.includes(name)
    : !filter.hidden.includes(name);
}

export interface ToggleResult {
  filter: GraphFilter;
  /** Aviso para mostrar quando a ação não foi aplicada. */
  blocked?: string;
}

const without = (list: string[], name: string): string[] => list.filter((n) => n !== name);

/**
 * Alterna a visibilidade da branch. Com isolamento ativo, entra ou sai de
 * `isolated` (a última que sai desfaz o isolamento); senão, entra ou sai de
 * `hidden`. A branch atual não se oculta: devolve o filtro intacto e o aviso.
 */
export function toggleVisible(
  filter: GraphFilter,
  name: string,
  current: string | undefined,
): ToggleResult {
  if (filter.isolated.length > 0) {
    const isolated = filter.isolated.includes(name)
      ? without(filter.isolated, name)
      : [...filter.isolated, name];
    return { filter: { hidden: filter.hidden, isolated } };
  }
  if (filter.hidden.includes(name)) {
    return { filter: { hidden: without(filter.hidden, name), isolated: [] } };
  }
  if (name === current) {
    return {
      filter,
      blocked: `Não dá para ocultar a branch atual (${name}): o HEAD sempre aparece no grafo.`,
    };
  }
  return { filter: { hidden: [...filter.hidden, name], isolated: [] } };
}

/** "Mostrar só esta": troca o filtro inteiro por um isolamento. */
export function isolateOnly(_filter: GraphFilter, name: string): GraphFilter {
  return { hidden: [], isolated: [name] };
}

/** Tira do filtro os nomes que não existem mais. Sem mudança, devolve o mesmo objeto. */
export function pruneFilter(filter: GraphFilter, existing: readonly string[]): GraphFilter {
  const hidden = filter.hidden.filter((n) => existing.includes(n));
  const isolated = filter.isolated.filter((n) => existing.includes(n));
  return hidden.length === filter.hidden.length && isolated.length === filter.isolated.length
    ? filter
    : { hidden, isolated };
}
