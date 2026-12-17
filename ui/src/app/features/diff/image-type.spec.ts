import {
  MAX_IMAGE_BYTES,
  exceedsImageLimit,
  formatBytes,
  imageMimeByPath,
  imageSides,
  resolveImageMime,
  sizeChange,
  sniffImageMime,
} from './image-type';

const u8 = (...b: number[]) => Uint8Array.from(b);
const text = (s: string) => new TextEncoder().encode(s);

const PNG = u8(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13);
const JPG = u8(0xff, 0xd8, 0xff, 0xe0, 0, 16);
const GIF89 = text('GIF89a\x01\0\x01\0');
const GIF87 = text('GIF87a\x01\0\x01\0');
const WEBP = u8(0x52, 0x49, 0x46, 0x46, 1, 2, 3, 4, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50);
const BMP = u8(0x42, 0x4d, 1, 2, 3, 4, 0, 0, 0, 0);
const ICO = u8(0, 0, 1, 0, 1, 0, 16, 16);

describe('imageMimeByPath', () => {
  it('reconhece as sete extensões, sem diferenciar maiúsculas', () => {
    expect(imageMimeByPath('a.png')).toBe('image/png');
    expect(imageMimeByPath('a.jpg')).toBe('image/jpeg');
    expect(imageMimeByPath('a.JPEG')).toBe('image/jpeg');
    expect(imageMimeByPath('a.gif')).toBe('image/gif');
    expect(imageMimeByPath('a.webp')).toBe('image/webp');
    expect(imageMimeByPath('a.bmp')).toBe('image/bmp');
    expect(imageMimeByPath('a.ico')).toBe('image/x-icon');
    expect(imageMimeByPath('Logo.SVG')).toBe('image/svg+xml');
  });

  it('usa só a última extensão do nome, em qualquer pasta', () => {
    expect(imageMimeByPath('assets/v1.2/foto antiga.final.png')).toBe('image/png');
    expect(imageMimeByPath('a.png.txt')).toBeUndefined();
    expect(imageMimeByPath('pasta.png/leia-me')).toBeUndefined();
  });

  it('não reconhece o que não é imagem', () => {
    expect(imageMimeByPath('README')).toBeUndefined();
    expect(imageMimeByPath('png')).toBeUndefined();
    expect(imageMimeByPath('.png')).toBeUndefined();
    expect(imageMimeByPath('a.tiff')).toBeUndefined();
  });
});

describe('sniffImageMime', () => {
  it('reconhece cada formato binário pela assinatura', () => {
    expect(sniffImageMime(PNG)).toBe('image/png');
    expect(sniffImageMime(JPG)).toBe('image/jpeg');
    expect(sniffImageMime(GIF89)).toBe('image/gif');
    expect(sniffImageMime(GIF87)).toBe('image/gif');
    expect(sniffImageMime(WEBP)).toBe('image/webp');
    expect(sniffImageMime(BMP)).toBe('image/bmp');
    expect(sniffImageMime(ICO)).toBe('image/x-icon');
  });

  it('rejeita texto, ponteiro de LFS, RIFF que não é webp e arquivos curtos', () => {
    expect(sniffImageMime(text('hello world'))).toBeUndefined();
    expect(
      sniffImageMime(text('version https://git-lfs.github.com/spec/v1\noid sha256:ab\nsize 3\n')),
    ).toBeUndefined();
    expect(
      sniffImageMime(u8(0x52, 0x49, 0x46, 0x46, 1, 2, 3, 4, 0x57, 0x41, 0x56, 0x45)),
    ).toBeUndefined();
    expect(sniffImageMime(u8(0x89, 0x50))).toBeUndefined();
    expect(sniffImageMime(u8())).toBeUndefined();
  });
});

describe('resolveImageMime', () => {
  it('a assinatura vence a extensão', () => {
    expect(resolveImageMime('foto.jpg', PNG)).toBe('image/png');
    expect(resolveImageMime('sem-extensao', GIF89)).toBe('image/gif');
  });

  it('extensão de imagem com conteúdo que não é imagem não vira imagem', () => {
    expect(resolveImageMime('foto.png', text('version https://git-lfs'))).toBeUndefined();
    expect(resolveImageMime('foto.png', u8())).toBeUndefined();
  });

  it('svg: só pela extensão e só se o texto tiver <svg', () => {
    const svg = text('<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"></svg>');
    expect(resolveImageMime('icone.svg', svg)).toBe('image/svg+xml');
    const withProlog = text('﻿<?xml version="1.0"?>\n<!-- c -->\n<SVG viewBox="0 0 1 1"/>');
    expect(resolveImageMime('icone.svg', withProlog)).toBe('image/svg+xml');
    expect(resolveImageMime('icone.svg', text('<html><body>oi</body></html>'))).toBeUndefined();
    expect(resolveImageMime('icone.txt', svg)).toBeUndefined();
  });
});

describe('exceedsImageLimit', () => {
  it('20 MiB passa; 1 byte a mais não', () => {
    expect(MAX_IMAGE_BYTES).toBe(20 * 1024 * 1024);
    expect(exceedsImageLimit(0)).toBe(false);
    expect(exceedsImageLimit(MAX_IMAGE_BYTES)).toBe(false);
    expect(exceedsImageLimit(MAX_IMAGE_BYTES + 1)).toBe(true);
  });
});

describe('imageSides', () => {
  const sha = 'a'.repeat(40);

  it('commit: pai (primeiro pai) e o commit; renomeada pede o nome antigo no antes', () => {
    expect(imageSides({ kind: 'commit', commit: sha }, 'img/a.png')).toEqual({
      before: { rev: `${sha}^`, path: 'img/a.png' },
      after: { rev: sha, path: 'img/a.png' },
    });
    expect(imageSides({ kind: 'commit', commit: sha }, 'novo.png', 'velho.png')).toEqual({
      before: { rev: `${sha}^`, path: 'velho.png' },
      after: { rev: sha, path: 'novo.png' },
    });
  });

  it('stage: HEAD contra o índice', () => {
    expect(imageSides({ kind: 'staged' }, 'a.png')).toEqual({
      before: { rev: 'HEAD', path: 'a.png' },
      after: { rev: ':0', path: 'a.png' },
    });
    expect(imageSides({ kind: 'staged' }, 'novo.png', 'velho.png').before).toEqual({
      rev: 'HEAD',
      path: 'velho.png',
    });
  });

  it('fora do stage: índice contra a árvore de trabalho', () => {
    expect(imageSides({ kind: 'unstaged' }, 'a.png')).toEqual({
      before: { rev: ':0', path: 'a.png' },
      after: { rev: '', path: 'a.png' },
    });
  });

  it('não rastreado: só o depois', () => {
    expect(imageSides({ kind: 'untracked' }, 'a.png')).toEqual({
      after: { rev: '', path: 'a.png' },
    });
  });
});

describe('formatBytes e sizeChange', () => {
  it('formata em B, KB e MB com vírgula', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1024)).toBe('1 KB');
    expect(formatBytes(1536)).toBe('1,5 KB');
    expect(formatBytes(5 * 1024 * 1024)).toBe('5 MB');
  });

  it('mostra a diferença assinada, ou nada quando falta um lado', () => {
    expect(sizeChange(1024, 3072)).toBe('+2 KB');
    expect(sizeChange(3072, 1536)).toBe('−1,5 KB');
    expect(sizeChange(2048, 2048)).toBe('sem mudança');
    expect(sizeChange(undefined, 10)).toBe('');
    expect(sizeChange(10, undefined)).toBe('');
  });
});
