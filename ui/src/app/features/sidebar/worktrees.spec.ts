import type { Worktree } from '../../core/ipc/bindings/Worktree';
import { branchInUse, defaultWorktreePath, inUseMessage, worktreeLabel } from './worktrees';

function wt(path: string, extra: Partial<Worktree> = {}): Worktree {
  return {
    path,
    bare: false,
    main: false,
    current: false,
    locked: false,
    prunable: false,
    ...extra,
  };
}

describe('worktrees', () => {
  it('worktreeLabel usa o nome da pasta, com / ou \\', () => {
    expect(worktreeLabel(wt('/home/a/projeto-x'))).toBe('projeto-x');
    expect(worktreeLabel(wt('C:\\Users\\a\\projeto-y\\'))).toBe('projeto-y');
    expect(worktreeLabel(wt('/'))).toBe('/');
  });

  it('branchInUse ignora a worktree aberta e acha a outra', () => {
    const list = [
      wt('/r/main', { branch: 'main', current: true, main: true }),
      wt('/r/feat', { branch: 'feature/x' }),
      wt('/r/solta'),
    ];
    expect(branchInUse(list, 'feature/x')?.path).toBe('/r/feat');
    expect(branchInUse(list, 'main')).toBeUndefined();
    expect(branchInUse(list, 'outra')).toBeUndefined();
  });

  it('defaultWorktreePath sugere pasta irmã e troca / da branch por -', () => {
    expect(defaultWorktreePath('/home/a/arauto', 'feature/login')).toBe(
      '/home/a/arauto-feature-login',
    );
    expect(defaultWorktreePath('C:\\dev\\arauto', 'fix')).toBe('C:\\dev\\arauto-fix');
    expect(defaultWorktreePath('/home/a/arauto/', 'x')).toBe('/home/a/arauto-x');
    expect(defaultWorktreePath('/home/a/arauto', '')).toBe('/home/a/arauto-worktree');
  });

  it('inUseMessage mostra o caminho da outra worktree', () => {
    const msg = inUseMessage('feature/x', wt('/r/feat', { branch: 'feature/x' }));
    expect(msg).toContain('feature/x');
    expect(msg).toContain('/r/feat');
  });
});
