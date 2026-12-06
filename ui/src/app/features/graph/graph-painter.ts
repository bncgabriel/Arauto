import type { GraphRow } from '../../core/graph/graph-wire';

export const GRAPH_METRICS = {
  rowHeight: 52,
  laneWidth: 16,
  /** Largura máxima da coluna do grafo; lanes além disso ficam cortadas. */
  maxColumnWidth: 300,
  laneX: (lane: number) => 16 + lane * 16,
  nodeRadius: 5,
};

export interface PaintOptions {
  width: number;
  height: number;
  scrollTop: number;
  head?: string;
  /** Commit selecionado: nó em destaque. */
  selected?: string;
  palette: string[];
}

/**
 * Desenha as linhas visíveis. Cada linha ocupa `rowHeight`, com o nó no meio.
 * Commit comum: ponto cheio na cor da lane. Merge: anel vazado. HEAD e
 * selecionado: anel extra em volta.
 */
export function drawGraph(
  ctx: CanvasRenderingContext2D,
  rows: readonly { index: number; row: GraphRow }[],
  opts: PaintOptions,
): void {
  const { rowHeight: h, laneX: x, nodeRadius: r } = GRAPH_METRICS;
  const color = (c: number) => opts.palette[c % opts.palette.length];
  ctx.clearRect(0, 0, opts.width, opts.height);
  ctx.lineCap = 'round';
  ctx.lineWidth = 2;

  for (const { index, row } of rows) {
    const top = index * h - opts.scrollTop;
    const mid = top + h / 2;
    const bottom = top + h;
    const nodeX = x(row.lane);
    for (const s of row.segments) {
      ctx.strokeStyle = color(s.color);
      ctx.beginPath();
      const sx = x(s.lane);
      if (s.kind === 'pass') {
        ctx.moveTo(sx, top);
        ctx.lineTo(sx, bottom);
      } else if (s.kind === 'in') {
        ctx.moveTo(sx, top);
        if (sx === nodeX) ctx.lineTo(nodeX, mid);
        else ctx.bezierCurveTo(sx, mid, nodeX, top + h / 4, nodeX, mid);
      } else {
        ctx.moveTo(nodeX, mid);
        if (sx === nodeX) ctx.lineTo(sx, bottom);
        else ctx.bezierCurveTo(nodeX, bottom - h / 4, sx, mid, sx, bottom);
      }
      ctx.stroke();
    }
  }

  for (const { index, row } of rows) {
    const mid = index * h - opts.scrollTop + h / 2;
    const nodeX = x(row.lane);
    const c = color(row.color);
    const isMerge = row.segments.filter((s) => s.kind === 'out').length > 1;
    ctx.beginPath();
    ctx.arc(nodeX, mid, r, 0, Math.PI * 2);
    if (isMerge) {
      ctx.fillStyle = getComputedBackground(ctx);
      ctx.fill();
      ctx.strokeStyle = c;
      ctx.lineWidth = 2;
      ctx.stroke();
    } else {
      ctx.fillStyle = c;
      ctx.fill();
    }
    if (row.id === opts.head || row.id === opts.selected) {
      ctx.strokeStyle = c;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(nodeX, mid, r + 4, 0, Math.PI * 2);
      ctx.stroke();
    }
  }
}

/** Cor de fundo para "furar" o nó de merge (a mesma da superfície). */
function getComputedBackground(ctx: CanvasRenderingContext2D): string {
  return getComputedStyle(ctx.canvas).getPropertyValue('--surface').trim() || '#0d1117';
}
