import type { FileChange } from '../../core/ipc/bindings/FileChange';

/** Texto salvo (base) e texto atual do editor, sempre com quebras `\n`. */
export interface EditBuffer {
  saved: string;
  current: string;
}

/** O editor trabalha com `\n`; o Rust devolve o fim de linha original ao gravar. */
export function normalizeEol(text: string): string {
  return text.replace(/\r\n/g, '\n');
}

export function openBuffer(raw: string): EditBuffer {
  const text = normalizeEol(raw);
  return { saved: text, current: text };
}

export function withEdit(b: EditBuffer, text: string): EditBuffer {
  return { ...b, current: text };
}

/** `text` é o que foi gravado; edições feitas durante o salvamento continuam sujas. */
export function afterSave(b: EditBuffer, text: string): EditBuffer {
  return { saved: text, current: b.current };
}

export function isDirty(b: EditBuffer): boolean {
  return b.saved !== b.current;
}

/** Dá para editar o arquivo da árvore de trabalho? Não, se foi apagado ou está em conflito. */
export function canEditChange(file: FileChange | undefined): boolean {
  if (!file || file.conflicted) return false;
  return file.unstaged !== 'deleted' && !(file.staged === 'deleted' && !file.unstaged);
}
