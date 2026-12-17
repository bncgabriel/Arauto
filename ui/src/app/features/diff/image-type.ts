/** Maior imagem (por lado) que o diff carrega; o núcleo Rust recusa acima disso. */
export const MAX_IMAGE_BYTES = 20 * 1024 * 1024;

export type ImageMime =
  | 'image/png'
  | 'image/jpeg'
  | 'image/gif'
  | 'image/webp'
  | 'image/bmp'
  | 'image/x-icon'
  | 'image/svg+xml';

const BY_EXT: Record<string, ImageMime> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  bmp: 'image/bmp',
  ico: 'image/x-icon',
  svg: 'image/svg+xml',
};

/** Tipo pela extensão do último trecho do caminho. */
export function imageMimeByPath(path: string): ImageMime | undefined {
  const name = path.slice(path.lastIndexOf('/') + 1);
  const dot = name.lastIndexOf('.');
  if (dot <= 0) return undefined;
  return BY_EXT[name.slice(dot + 1).toLowerCase()];
}

function startsWith(bytes: Uint8Array, sig: number[], offset = 0): boolean {
  return bytes.length >= offset + sig.length && sig.every((b, i) => bytes[offset + i] === b);
}

const ascii = (s: string) => [...s].map((c) => c.charCodeAt(0));

/** Tipo pela assinatura dos bytes (os formatos binários; SVG é texto). */
export function sniffImageMime(bytes: Uint8Array): ImageMime | undefined {
  if (startsWith(bytes, [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])) return 'image/png';
  if (startsWith(bytes, [0xff, 0xd8, 0xff])) return 'image/jpeg';
  if (startsWith(bytes, ascii('GIF87a')) || startsWith(bytes, ascii('GIF89a'))) return 'image/gif';
  if (startsWith(bytes, ascii('RIFF')) && startsWith(bytes, ascii('WEBP'), 8)) return 'image/webp';
  if (startsWith(bytes, ascii('BM'))) return 'image/bmp';
  if (startsWith(bytes, [0, 0, 1, 0])) return 'image/x-icon';
  return undefined;
}

function looksLikeSvg(bytes: Uint8Array): boolean {
  const head = new TextDecoder().decode(bytes.subarray(0, 4096));
  return /<svg[\s>/]/i.test(head);
}

/** Tipo a usar no blob: a assinatura vence; SVG só pela extensão e com `<svg` no texto. */
export function resolveImageMime(path: string, bytes: Uint8Array): ImageMime | undefined {
  const sniffed = sniffImageMime(bytes);
  if (sniffed) return sniffed;
  return imageMimeByPath(path) === 'image/svg+xml' && looksLikeSvg(bytes)
    ? 'image/svg+xml'
    : undefined;
}

export function exceedsImageLimit(size: number): boolean {
  return size > MAX_IMAGE_BYTES;
}

/** Um lado do diff: qual revisão e qual caminho pedir a `file_blob`. */
export interface BlobRef {
  rev: string;
  path: string;
}

export interface ImageSides {
  before?: BlobRef;
  after?: BlobRef;
}

export type ImageSource =
  | { kind: 'commit'; commit: string }
  | { kind: 'staged' }
  | { kind: 'unstaged' }
  | { kind: 'untracked' };

/** O que pedir a `file_blob` para o antes e o depois de cada situação do painel. */
export function imageSides(source: ImageSource, path: string, oldPath?: string): ImageSides {
  const from = oldPath ?? path;
  switch (source.kind) {
    case 'commit':
      return {
        before: { rev: `${source.commit}^`, path: from },
        after: { rev: source.commit, path },
      };
    case 'staged':
      return { before: { rev: 'HEAD', path: from }, after: { rev: ':0', path } };
    case 'unstaged':
      return { before: { rev: ':0', path }, after: { rev: '', path } };
    case 'untracked':
      return { after: { rev: '', path } };
  }
}

function number(n: number): string {
  return (Math.round(n * 10) / 10).toString().replace('.', ',');
}

export function formatBytes(size: number): string {
  if (size < 1024) return `${size} B`;
  if (size < 1024 * 1024) return `${number(size / 1024)} KB`;
  return `${number(size / (1024 * 1024))} MB`;
}

/** "+2 KB", "−1,5 KB" ou "sem mudança"; vazio se faltar um dos lados. */
export function sizeChange(before?: number, after?: number): string {
  if (before === undefined || after === undefined) return '';
  if (before === after) return 'sem mudança';
  return `${after > before ? '+' : '−'}${formatBytes(Math.abs(after - before))}`;
}
