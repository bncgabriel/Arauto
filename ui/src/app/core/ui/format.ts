import { signal } from '@angular/core';

const relative = new Intl.RelativeTimeFormat('pt-BR', { numeric: 'auto' });
const exactDay = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'medium' });
const exact = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'medium', timeStyle: 'short' });

/** Datas relativas ("há 2 horas") ou exatas, conforme as configurações. */
const dateStyle = signal<'relative' | 'absolute'>('relative');

export function setDateStyle(style: 'relative' | 'absolute'): void {
  dateStyle.set(style);
}

/** Data e hora exatas ("8 de dez. de 2026 14:03"), para dicas e para o estilo exato. */
export function exactTime(seconds: number): string {
  return exact.format(new Date(seconds * 1000));
}
const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ['year', 365 * 86400],
  ['month', 30 * 86400],
  ['week', 7 * 86400],
  ['day', 86400],
  ['hour', 3600],
  ['minute', 60],
];

/** "há 3 dias", "ontem", "agora" a partir de segundos desde 1970. */
export function relativeTime(seconds: number, now = Date.now() / 1000): string {
  if (dateStyle() === 'absolute') return exactTime(seconds);
  const diff = seconds - now;
  for (const [unit, size] of UNITS) {
    if (Math.abs(diff) >= size) return relative.format(Math.round(diff / size), unit);
  }
  return 'agora';
}

/** "hoje", "ontem" ou "há N dias" para datas de calendário (ms desde 1970). */
export function relativeDay(ms: number, now = new Date()): string {
  if (dateStyle() === 'absolute') return exactDay.format(new Date(ms));
  const day = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  const days = Math.round((day(now) - day(new Date(ms))) / 86400000);
  if (days <= 0) return 'hoje';
  if (days === 1) return 'ontem';
  return relativeTime(ms / 1000, now.getTime() / 1000);
}

/** Cor estável de lane por texto (bolinha de branch, repositório…). */
export function laneFor(text: string): string {
  let h = 0;
  for (const ch of text) h = (h * 31 + ch.charCodeAt(0)) | 0;
  return `var(--lane-${Math.abs(h) % 8})`;
}

/** Caminho com a pasta pessoal abreviada para ~. */
export function shortPath(path: string): string {
  return path.replace(/^\/home\/[^/]+(?=\/|$)/, '~').replace(/^\/Users\/[^/]+(?=\/|$)/, '~');
}
