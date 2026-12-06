import type { Blame } from '../../core/ipc/bindings/Blame';
import { blameRows } from './blame-view';

describe('blameRows', () => {
  const blame: Blame = {
    commits: [
      { sha: 'a'.repeat(40), summary: 'um', author: 'Ana', time: 1000, uncommitted: false },
      { sha: 'b'.repeat(40), summary: 'dois', author: 'Bia', time: 2000, uncommitted: false },
      { sha: '0'.repeat(40), summary: '', author: 'Not Committed Yet', time: 0, uncommitted: true },
    ],
    hunks: [
      { commit: 0, start: 1, lines: ['x', 'y'] },
      { commit: 1, start: 3, lines: ['z'] },
      { commit: 2, start: 4, lines: ['novo'] },
    ],
    truncated: false,
  };

  it('marca o começo de cada trecho, alterna e mede a idade', () => {
    const rows = blameRows(blame, 3000);
    expect(rows.map((r) => r.number)).toEqual([1, 2, 3, 4]);
    expect(rows.map((r) => r.head?.sha ?? '-')).toEqual(['aaaaaaa', '-', 'bbbbbbb', '']);
    expect(rows.map((r) => r.odd)).toEqual([false, false, true, false]);
    expect(rows[0].age).toBe(0);
    expect(rows[3].age).toBe(1);
    expect(rows[3].head).toEqual(
      expect.objectContaining({
        author: 'Você',
        summary: 'Ainda não commitado',
        uncommitted: true,
      }),
    );
  });
});
