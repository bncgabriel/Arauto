import type { GraphRow } from '../../core/graph/graph-wire';

export const GRAPH_METRICS = {
  rowHeight: 40,
  laneWidth: 24,
  /** Largura mínima e máxima da coluna do grafo; lanes além do máximo ficam cortadas. */
  minColumnWidth: 104,
  maxColumnWidth: 320,
  laneX: (lane: number) => 28 + lane * 24,
  nodeRadius: 5,
};

/** Linha de alterações locais (WIP) acima de tudo, ligada ao commit do HEAD. */
export interface WipMarker {
  /** Lane e cor do HEAD; sem a linha do HEAD carregada, usa a lane 0. */
  lane: number;
  color: number;
  /** Índice da linha do HEAD no grafo, se conhecido. */
  headIndex?: number;
}

export interface PaintOptions {
  width: number;
  height: number;
  scrollTop: number;
  /** Linhas fixas antes do grafo (a linha WIP). */
  offset: number;
  head?: string;
  /** Commit selecionado: nó em destaque. */
  selected?: string;
  wip?: WipMarker;
  palette: string[];
  /** Cor de fundo, para "furar" nós. */
  background: string;
}

/**
 * Desenha as linhas visíveis. Cada linha ocupa `rowHeight`, com o nó no meio.
 * Commit comum: ponto cheio com contorno do fundo. Merge: ponto maior com
 * miolo vazado. HEAD: halo translúcido. Selecionado: anel.
 */
export function drawGraph(
  ctx: CanvasRenderingContext2D,
  rows: readonly { index: number; row: GraphRow }[],
  opts: PaintOptions,
): void {
  const { rowHeight: h, laneX: x, nodeRadius: r } = GRAPH_METRICS;
  const color = (c: number) => opts.palette[c % opts.palette.length];
  const topOf = (index: number) => (index + opts.offset) * h - opts.scrollTop;
  ctx.clearRect(0, 0, opts.width, opts.height);
  ctx.lineCap = 'round';
  ctx.lineWidth = 2;

  if (opts.wip) drawWip(ctx, opts.wip, opts, color(opts.wip.color));

  for (const { index, row } of rows) {
    const top = topOf(index);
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
        else ctx.bezierCurveTo(sx, top + h / 2, nodeX, top, nodeX, mid);
      } else {
        ctx.moveTo(nodeX, mid);
        if (sx === nodeX) ctx.lineTo(sx, bottom);
        else ctx.bezierCurveTo(nodeX, bottom, sx, mid, sx, bottom);
      }
      ctx.stroke();
    }
  }

  for (const { index, row } of rows) {
    const mid = topOf(index) + h / 2;
    const nodeX = x(row.lane);
    const c = color(row.color);
    const isMerge = row.segments.filter((s) => s.kind === 'out').length > 1;
    if (row.id === opts.head) {
      ctx.globalAlpha = 0.4;
      ctx.strokeStyle = c;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(nodeX, mid, r + 5, 0, Math.PI * 2);
      ctx.stroke();
      ctx.globalAlpha = 1;
    }
    if (isMerge) {
      ctx.fillStyle = c;
      ctx.beginPath();
      ctx.arc(nodeX, mid, r + 1, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = opts.background;
      ctx.beginPath();
      ctx.arc(nodeX, mid, 2.5, 0, Math.PI * 2);
      ctx.fill();
    } else {
      ctx.fillStyle = c;
      ctx.strokeStyle = opts.background;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(nodeX, mid, row.id === opts.head ? r + 1 : r, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
    if (row.id === opts.selected && row.id !== opts.head) {
      ctx.strokeStyle = c;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.arc(nodeX, mid, r + 4, 0, Math.PI * 2);
      ctx.stroke();
    }
  }
}

/** Nó tracejado da linha WIP e o traço tracejado até o HEAD. */
function drawWip(
  ctx: CanvasRenderingContext2D,
  wip: WipMarker,
  opts: PaintOptions,
  c: string,
): void {
  const { rowHeight: h, laneX: x, nodeRadius: r } = GRAPH_METRICS;
  const nodeX = x(wip.lane);
  const mid = h / 2 - opts.scrollTop;
  // Sem o HEAD carregado, o traço segue até o fim da área visível.
  const headMid =
    wip.headIndex === undefined
      ? opts.height
      : (wip.headIndex + opts.offset) * h + h / 2 - opts.scrollTop;
  ctx.strokeStyle = c;
  ctx.lineWidth = 2;
  ctx.setLineDash([3, 4]);
  ctx.beginPath();
  ctx.moveTo(nodeX, mid + r);
  ctx.lineTo(nodeX, headMid);
  ctx.stroke();
  ctx.setLineDash([2, 2]);
  ctx.fillStyle = opts.background;
  ctx.beginPath();
  ctx.arc(nodeX, mid, r, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();
  ctx.setLineDash([]);
}
