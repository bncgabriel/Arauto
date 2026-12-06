/** Trecho do texto com destaque nas letras que casaram com a busca. */
export interface MatchPart {
  text: string;
  hit: boolean;
}

/**
 * Busca simples para a command palette: primeiro a ocorrência contínua
 * (ignorando maiúsculas e acentos), senão as letras em ordem. Devolve a
 * pontuação (menor é melhor) e os trechos para destacar, ou `undefined`.
 */
export function match(
  text: string,
  query: string,
): { score: number; parts: MatchPart[] } | undefined {
  const q = fold(query.trim());
  if (!q) return { score: 0, parts: [{ text, hit: false }] };
  const t = fold(text);
  const at = t.indexOf(q);
  if (at >= 0) {
    return {
      score: at,
      parts: [
        { text: text.slice(0, at), hit: false },
        { text: text.slice(at, at + q.length), hit: true },
        { text: text.slice(at + q.length), hit: false },
      ].filter((p) => p.text),
    };
  }
  const hits: number[] = [];
  let from = 0;
  for (const ch of q) {
    const i = t.indexOf(ch, from);
    if (i < 0) return undefined;
    hits.push(i);
    from = i + 1;
  }
  const parts: MatchPart[] = [];
  let last = 0;
  for (const i of hits) {
    if (i > last) parts.push({ text: text.slice(last, i), hit: false });
    parts.push({ text: text[i], hit: true });
    last = i + 1;
  }
  if (last < text.length) parts.push({ text: text.slice(last), hit: false });
  return { score: 100 + hits[hits.length - 1] - hits[0], parts: merge(parts) };
}

function fold(s: string): string {
  return s.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();
}

function merge(parts: MatchPart[]): MatchPart[] {
  const out: MatchPart[] = [];
  for (const p of parts) {
    const prev = out[out.length - 1];
    if (prev && prev.hit === p.hit) prev.text += p.text;
    else out.push({ ...p });
  }
  return out;
}
