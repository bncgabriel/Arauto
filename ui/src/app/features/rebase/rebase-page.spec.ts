import { type RebaseRow, rebasePreview } from './rebase-page';

const row = (sha: string, action: RebaseRow['action'], message = sha): RebaseRow => ({
  sha: sha.padEnd(40, '0'),
  summary: `commit ${sha}`,
  author: 'Ana',
  action,
  message,
});

describe('rebasePreview', () => {
  it('junta squash e fixup ao commit acima e ignora os removidos', () => {
    const p = rebasePreview([
      row('a', 'pick'),
      row('b', 'squash'),
      row('c', 'drop'),
      row('d', 'fixup'),
      row('e', 'edit'),
    ]);
    expect(p.error).toBeUndefined();
    expect(p.commits).toEqual([
      { summary: 'commit a', joined: 2, paused: false },
      { summary: 'commit e', joined: 0, paused: true },
    ]);
  });

  it('usa a mensagem nova no reword e exige que ela exista', () => {
    expect(rebasePreview([row('a', 'reword', 'Novo título\ncorpo')]).commits[0].summary).toBe(
      'Novo título',
    );
    expect(rebasePreview([row('a', 'reword', '  ')]).error).toContain('mensagem nova');
  });

  it('recusa juntar quando não há commit acima', () => {
    expect(rebasePreview([row('a', 'drop'), row('b', 'fixup')]).error).toContain('commit b');
  });
});
