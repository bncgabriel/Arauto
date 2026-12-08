/** Nome da operação dentro de "Desfazer …" / "Refazer …". */
const NOUN: Record<string, string> = {
  Commit: 'commit',
  'Trocar de branch': 'troca de branch',
  'Criar branch': 'criação da branch',
  'Renomear branch': 'renomeação da branch',
  'Apagar branch': 'exclusão da branch',
  Merge: 'merge',
  Rebase: 'rebase',
  'Rebase interativo': 'rebase interativo',
  'Cherry-pick': 'cherry-pick',
  Revert: 'revert',
  Reset: 'reset',
  'Criar tag': 'criação da tag',
  'Apagar tag': 'exclusão da tag',
  Pull: 'pull',
  'Continuar ou abortar': 'operação em andamento',
  'Baixar pull request': 'download do pull request',
};

export function undoLabel(verb: 'Desfazer' | 'Refazer', op: string | undefined): string {
  if (!op) return verb;
  const noun = NOUN[op] ?? op.charAt(0).toLowerCase() + op.slice(1);
  return `${verb} ${noun}`;
}
