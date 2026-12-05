import { decodeWindow } from './graph-wire';

/** Mesmos bytes do teste `golden_bytes` em crates/arauto-repo/src/wire.rs. */
const GOLDEN = [
  '05000000',
  '09000000',
  '0300',
  '01000000',
  '14',
  '0102030405060708090a0b0c0d0e0f1011121314',
  '0100',
  '0200',
  '0100',
  '02',
  '0100',
  '0200',
  '00f1536500000000',
  '04000000',
  '6f6cc3a1',
  '03000000',
  '416e61',
  '0f000000',
  '616e61406578656d706c6f2e6f7267',
  '0100',
  '04000000',
  '6d61696e',
].join('');

function bytes(hex: string): ArrayBuffer {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out.buffer;
}

describe('decodeWindow', () => {
  it('lê os bytes gerados pelo Rust', () => {
    expect(decodeWindow(bytes(GOLDEN))).toEqual({
      start: 5,
      total: 9,
      maxWidth: 3,
      rows: [
        {
          id: '0102030405060708090a0b0c0d0e0f1011121314',
          lane: 1,
          color: 2,
          segments: [{ kind: 'out', lane: 1, color: 2 }],
          authorTime: 1_700_000_000,
          summary: 'olá',
          authorName: 'Ana',
          authorEmail: 'ana@exemplo.org',
          refs: ['main'],
        },
      ],
    });
  });

  it('recusa bytes truncados ou sobrando', () => {
    expect(() => decodeWindow(bytes(GOLDEN.slice(0, -2)))).toThrow();
    expect(() => decodeWindow(bytes(GOLDEN + '00'))).toThrow();
  });
});
