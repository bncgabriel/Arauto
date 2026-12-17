import type { PurgeBlocker } from '../../core/ipc/bindings/PurgeBlocker';
import type { PurgePreview } from '../../core/ipc/bindings/PurgePreview';
import type { PurgeRef } from '../../core/ipc/bindings/PurgeRef';

export type PurgeStep = 'secret' | 'preview' | 'confirm' | 'done';

/** Por que a reescrita não pode seguir, em linguagem de quem usa. */
export const BLOCKER_TEXT: Record<PurgeBlocker, string> = {
  invalid_path: 'O caminho não é válido. Use o caminho a partir da raiz do repositório.',
  path_not_in_history: 'Esse arquivo não aparece no histórico das branches e tags.',
  dirty_tree: 'Há alterações não commitadas. Faça commit ou guarde-as (stash) antes de reescrever.',
  operation_in_progress:
    'Há um merge, rebase ou outra operação em andamento. Conclua ou aborte antes.',
  detached_head: 'O HEAD está destacado. Troque para uma branch antes de reescrever.',
  shallow_clone: 'O repositório é um clone raso e só tem parte do histórico.',
  confirmation_mismatch: 'O texto digitado não confere com o caminho.',
  backup_diverged:
    'Alguma branch andou depois da reescrita; desfazer agora perderia esse trabalho.',
  backup_not_found: 'Esse backup não existe mais.',
};

/** Telas do assistente, na ordem. O segredo vem sempre primeiro. */
export const STEPS: readonly PurgeStep[] = ['secret', 'preview', 'confirm', 'done'];

/**
 * Pode ir à prévia: há um caminho e a pessoa confirmou que já revogou o
 * segredo (remover do histórico não adianta se a senha continua valendo).
 */
export function canReview(path: string, secretAcknowledged: boolean): boolean {
  return path.trim().length > 0 && secretAcknowledged;
}

/** A prévia não tem bloqueios e há commits para reescrever. */
export function canStart(preview: PurgePreview | undefined): boolean {
  return !!preview && preview.blockers.length === 0 && preview.affected_commits > 0;
}

/** Confirmação digitada: o caminho, exatamente. */
export function canConfirm(path: string, typed: string): boolean {
  return path.length > 0 && typed === path;
}

/** Atalho do caso simples: nada enviado, então basta parar de rastrear e ignorar. */
export function canUntrack(preview: PurgePreview | undefined): boolean {
  return !!preview && preview.tracked && !preview.already_pushed;
}

const plural = (n: number, one: string, many: string): string => `${n} ${n === 1 ? one : many}`;

/** "2 branches mudam, 1 já enviada." */
export function refsSummary(refs: readonly PurgeRef[]): string {
  if (!refs.length) return 'Nenhuma branch ou tag muda.';
  const branches = refs.filter((r) => r.kind === 'branch');
  const tags = refs.length - branches.length;
  const sent = branches.filter((r) => r.pushed).length;
  const parts: string[] = [];
  if (branches.length) parts.push(plural(branches.length, 'branch', 'branches'));
  if (tags) parts.push(plural(tags, 'tag', 'tags'));
  const verb = refs.length === 1 ? 'muda' : 'mudam';
  const head = parts.join(' e ');
  return sent
    ? `${head} ${verb}, ${plural(sent, 'já enviada', 'já enviadas')}.`
    : `${head} ${verb}.`;
}

/** Branches reescritas que têm remoto: cada uma é enviada por ação própria. */
export function pushTargets(refs: readonly PurgeRef[]): { branch: string; remote: string }[] {
  return refs
    .filter((r) => r.kind === 'branch' && r.pushed && r.remote)
    .map((r) => ({ branch: r.name, remote: (r.remote as string).split('/')[0] }));
}
