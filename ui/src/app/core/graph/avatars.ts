import { Injectable, signal } from '@angular/core';

const SETTING = 'arauto.avatars';

/** Endereço da foto do autor no GitHub a partir do email do commit. */
export function avatarUrl(email: string, size: number): string | undefined {
  const e = email.trim().toLowerCase();
  if (!e.includes('@')) return undefined;
  // Email "noreply" do GitHub traz o id da conta: `123+login@users.noreply.github.com`.
  const noreply = /^(\d+)\+[^@]+@users\.noreply\.github\.com$/.exec(e);
  if (noreply) return `https://avatars.githubusercontent.com/u/${noreply[1]}?s=${size}`;
  return `https://avatars.githubusercontent.com/u/e?email=${encodeURIComponent(e)}&s=${size}`;
}

/** Duas letras para o círculo quando não há foto: "Ana Souza" → "AS". */
export function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return '?';
  const first = parts[0][0] ?? '';
  const last = parts.length > 1 ? (parts[parts.length - 1][0] ?? '') : '';
  return (first + last).toUpperCase();
}

export type AvatarChoice = 'on' | 'off' | undefined;

function savedChoice(): AvatarChoice {
  const v = localStorage.getItem(SETTING);
  return v === 'on' || v === 'off' ? v : undefined;
}

/**
 * Fotos dos autores. Buscar a foto envia ao GitHub o email de cada autor do
 * histórico, então só acontece depois que a pessoa aceita (a escolha fica
 * salva); antes disso e se recusar, aparecem as iniciais. Emails cuja foto
 * falhou ficam marcados para não tentar de novo.
 */
@Injectable({ providedIn: 'root' })
export class AvatarCache {
  /** `undefined`: ainda não perguntou. */
  readonly choice = signal<AvatarChoice>(savedChoice());
  private readonly failed = signal<ReadonlySet<string>>(new Set());

  choose(on: boolean): void {
    const v = on ? 'on' : 'off';
    this.choice.set(v);
    localStorage.setItem(SETTING, v);
  }

  url(email: string, size = 64): string | undefined {
    if (this.choice() !== 'on') return undefined;
    const key = email.trim().toLowerCase();
    return this.failed().has(key) ? undefined : avatarUrl(key, size);
  }

  markFailed(email: string): void {
    const key = email.trim().toLowerCase();
    this.failed.update((s) => new Set(s).add(key));
  }
}
