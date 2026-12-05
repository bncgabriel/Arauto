import type { GraphRow } from '../../core/graph/graph-wire';

export const GRAPH_METRICS = {
  rowHeight: 26,
  laneWidth: 14,
  /** Largura máxima da coluna do grafo; lanes além disso ficam cortadas. */
  maxColumnWidth: 280,
  laneX: (lane: number) => 10 + lane * 14,
  nodeRadius: 4,
};

export interface PaintOptions {
  width: number;
  height: number;
  scrollTop: number;
  head?: string;
  palette: string[];
}

/** Desenha as linhas visíveis. Cada linha ocupa `rowHeight`, com o nó no meio. */
export function drawGraph(
  ctx: CanvasRenderingContext2D,
  rows: readonly { index: number; row: GraphRow }[],
  opts: PaintOptions,
): void {
  const { rowHeight: h, laneX: x, nodeRadius } = GRAPH_METRICS;
  const color = (c: number) => opts.palette[c % opts.palette.length];
  ctx.clearRect(0, 0, opts.width, opts.height);
  ctx.lineWidth = 2;
  ctx.lineCap = 'round';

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
        else ctx.bezierCurveTo(sx, top + h / 4, nodeX, mid - h / 4, nodeX, mid);
      } else {
        ctx.moveTo(nodeX, mid);
        if (sx === nodeX) ctx.lineTo(sx, bottom);
        else ctx.bezierCurveTo(nodeX, mid + h / 4, sx, bottom - h / 4, sx, bottom);
      }
      ctx.stroke();
    }

    ctx.fillStyle = color(row.color);
    ctx.beginPath();
    ctx.arc(nodeX, mid, nodeRadius, 0, Math.PI * 2);
    ctx.fill();
    if (row.id === opts.head) {
      ctx.strokeStyle = color(row.color);
      ctx.beginPath();
      ctx.arc(nodeX, mid, nodeRadius + 3, 0, Math.PI * 2);
      ctx.stroke();
    }
  }
}
