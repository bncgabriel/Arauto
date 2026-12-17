import type { FileChange } from '../../core/ipc/bindings/FileChange';
import {
  afterSave,
  canEditChange,
  isDirty,
  normalizeEol,
  openBuffer,
  withEdit,
} from './edit-buffer';

describe('normalizeEol', () => {
  it('troca CRLF por LF e deixa o resto', () => {
    expect(normalizeEol('a\r\nb\nc')).toBe('a\nb\nc');
    expect(normalizeEol('')).toBe('');
  });
});

describe('estado sujo', () => {
  it('abre limpo, mesmo com CRLF', () => {
    const b = openBuffer('a\r\nb\r\n');
    expect(b.saved).toBe('a\nb\n');
    expect(isDirty(b)).toBe(false);
  });

  it('editar suja e voltar ao texto original limpa', () => {
    let b = openBuffer('a\n');
    b = withEdit(b, 'ab\n');
    expect(isDirty(b)).toBe(true);
    b = withEdit(b, 'a\n');
    expect(isDirty(b)).toBe(false);
  });

  it('salvar limpa e vira a nova base', () => {
    let b = withEdit(openBuffer('a\n'), 'ab\n');
    b = afterSave(b, 'ab\n');
    expect(isDirty(b)).toBe(false);
    expect(isDirty(withEdit(b, 'abc\n'))).toBe(true);
  });

  it('editar durante o salvamento continua sujo', () => {
    let b = withEdit(openBuffer('a\n'), 'ab\n');
    b = withEdit(b, 'abc\n');
    b = afterSave(b, 'ab\n');
    expect(isDirty(b)).toBe(true);
  });
});

describe('canEditChange', () => {
  const f = (over: Partial<FileChange>): FileChange => ({
    path: 'a.txt',
    conflicted: false,
    ...over,
  });
  it('permite modificado, adicionado e não rastreado', () => {
    expect(canEditChange(f({ unstaged: 'modified' }))).toBe(true);
    expect(canEditChange(f({ staged: 'added' }))).toBe(true);
    expect(canEditChange(f({ unstaged: 'untracked' }))).toBe(true);
    expect(canEditChange(f({ staged: 'modified', unstaged: 'modified' }))).toBe(true);
  });
  it('recusa apagado, em conflito ou sem status', () => {
    expect(canEditChange(f({ unstaged: 'deleted' }))).toBe(false);
    expect(canEditChange(f({ staged: 'deleted' }))).toBe(false);
    expect(canEditChange(f({ conflicted: true, unstaged: 'modified' }))).toBe(false);
    expect(canEditChange(undefined)).toBe(false);
  });
});
