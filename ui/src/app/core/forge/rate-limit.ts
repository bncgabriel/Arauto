/**
 * Aviso do limite de requisições da API do provedor. Lógica pura: o `reset_at`
 * vem do evento `forge://rate-limit` em segundos Unix.
 */

function two(n: number): string {
  return String(n).padStart(2, '0');
}

/**
 * "Limite da API atingido, volta às 15:05" (hora local), ou `undefined` se o
 * instante já passou ou não existe.
 */
export function rateLimitMessage(
  resetAt: number | undefined,
  now: number = Date.now(),
): string | undefined {
  if (resetAt === undefined || resetAt * 1000 <= now) return undefined;
  const at = new Date(resetAt * 1000);
  return `Limite da API atingido, volta às ${two(at.getHours())}:${two(at.getMinutes())}`;
}
