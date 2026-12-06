/**
 * Decodificador do formato binário de `arauto_repo::wire` (Rust). Os dois lados
 * são testados contra os mesmos bytes fixos.
 */

export type Segment =
  | { kind: 'pass'; lane: number; color: number }
  | { kind: 'in'; lane: number; color: number }
  | { kind: 'out'; lane: number; color: number };

export interface GraphRow {
  id: string;
  lane: number;
  color: number;
  segments: Segment[];
  /** Segundos desde a época Unix. */
  authorTime: number;
  summary: string;
  authorName: string;
  authorEmail: string;
  refs: string[];
}

export interface GraphWindow {
  start: number;
  total: number;
  maxWidth: number;
  rows: GraphRow[];
}

const KINDS = ['pass', 'in', 'out'] as const;
const utf8 = new TextDecoder();

export function decodeWindow(buffer: ArrayBuffer): GraphWindow {
  const view = new DataView(buffer);
  let at = 0;
  const u8 = () => view.getUint8(at++);
  const u16 = () => {
    const v = view.getUint16(at, true);
    at += 2;
    return v;
  };
  const u32 = () => {
    const v = view.getUint32(at, true);
    at += 4;
    return v;
  };
  const i64 = () => {
    const v = Number(view.getBigInt64(at, true));
    at += 8;
    return v;
  };
  const str = () => {
    const len = u32();
    const s = utf8.decode(new Uint8Array(buffer, at, len));
    at += len;
    return s;
  };

  const start = u32();
  const total = u32();
  const maxWidth = u16();
  const count = u32();
  const rows: GraphRow[] = [];
  for (let r = 0; r < count; r++) {
    const idLen = u8();
    let id = '';
    for (let i = 0; i < idLen; i++) id += u8().toString(16).padStart(2, '0');
    const lane = u16();
    const color = u16();
    const n = u16();
    const segments: Segment[] = [];
    for (let i = 0; i < n; i++) {
      const kind = KINDS[u8()];
      if (!kind) throw new Error('segmento do grafo com tipo desconhecido');
      segments.push({ kind, lane: u16(), color: u16() });
    }
    const authorTime = i64();
    const summary = str();
    const authorName = str();
    const authorEmail = str();
    const refs = Array.from({ length: u16() }, str);
    rows.push({ id, lane, color, segments, authorTime, summary, authorName, authorEmail, refs });
  }
  if (at !== buffer.byteLength) throw new Error('janela do grafo com bytes sobrando');
  return { start, total, maxWidth, rows };
}
