import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { rateLimitMessage } from './rate-limit';
import { RateLimitStore } from './rate-limit.store';

/** Segundos Unix de uma hora local qualquer. */
function local(h: number, m: number, s = 0): number {
  return new Date(2026, 11, 17, h, m, s).getTime() / 1000;
}

describe('rateLimitMessage', () => {
  it('diz a hora local em HH:MM para um instante futuro', () => {
    const now = local(15, 0) * 1000;
    expect(rateLimitMessage(local(15, 5), now)).toBe('Limite da API atingido, volta às 15:05');
  });

  it('põe zero à esquerda na hora e no minuto', () => {
    const now = local(7, 0) * 1000;
    expect(rateLimitMessage(local(9, 3), now)).toBe('Limite da API atingido, volta às 09:03');
  });

  it('não mostra nada para instante passado, igual a agora ou ausente', () => {
    const now = local(15, 10) * 1000;
    expect(rateLimitMessage(local(15, 5), now)).toBeUndefined();
    expect(rateLimitMessage(local(15, 10), now)).toBeUndefined();
    expect(rateLimitMessage(undefined, now)).toBeUndefined();
  });
});

describe('RateLimitStore', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 11, 17, 15, 0, 0));
  });
  afterEach(() => vi.useRealTimers());

  it('um evento define o aviso', () => {
    const store = TestBed.inject(RateLimitStore);
    expect(store.message()).toBeUndefined();
    store.apply({ reset_at: local(15, 5) });
    expect(store.message()).toBe('Limite da API atingido, volta às 15:05');
  });

  it('um evento menor não encurta o maior', () => {
    const store = TestBed.inject(RateLimitStore);
    store.apply({ reset_at: local(15, 30) });
    store.apply({ reset_at: local(15, 5) });
    expect(store.message()).toBe('Limite da API atingido, volta às 15:30');
    store.apply({ reset_at: local(15, 45) });
    expect(store.message()).toBe('Limite da API atingido, volta às 15:45');
  });

  it('o aviso some quando o instante passa', () => {
    const store = TestBed.inject(RateLimitStore);
    store.apply({ reset_at: local(15, 5) });
    vi.advanceTimersByTime(4 * 60 * 1000);
    expect(store.message()).toBeDefined();
    vi.advanceTimersByTime(61 * 1000);
    expect(store.message()).toBeUndefined();
  });

  it('um limite novo depois do anterior ter passado volta a avisar', () => {
    const store = TestBed.inject(RateLimitStore);
    store.apply({ reset_at: local(15, 5) });
    vi.advanceTimersByTime(6 * 60 * 1000);
    expect(store.message()).toBeUndefined();
    store.apply({ reset_at: local(15, 20) });
    expect(store.message()).toBe('Limite da API atingido, volta às 15:20');
  });
});
