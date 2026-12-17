import type { Worktree } from '../../core/ipc/bindings/Worktree';

/** Nome da pasta da worktree, para a lista. */
export function worktreeLabel(w: Pick<Worktree, 'path'>): string {
  const parts = w.path.split(/[\\/]/).filter(Boolean);
  return parts.at(-1) ?? w.path;
}

/** Worktree, que não seja a aberta, em que a branch está em uso. */
export function branchInUse(list: Worktree[], branch: string): Worktree | undefined {
  return list.find((w) => !w.current && w.branch === branch);
}

/** Pasta sugerida ao criar: irmã do repositório, `<repo>-<branch>`. */
export function defaultWorktreePath(repoPath: string, branch: string): string {
  const base = repoPath.replace(/[\\/]+$/, '');
  const slug =
    branch
      .trim()
      .replace(/[\\/:*?"<>|\s]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'worktree';
  return `${base}-${slug}`;
}

/** Texto para quem tenta trocar para uma branch que está em outra worktree. */
export function inUseMessage(branch: string, w: Worktree): string {
  return `A branch ${branch} está em uso na worktree ${w.path}`;
}
