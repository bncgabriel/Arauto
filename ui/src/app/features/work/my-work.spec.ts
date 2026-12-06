import type { RefInfo } from '../../core/ipc/bindings/RefInfo';
import { branchesWithoutPull } from './my-work';

const ref = (name: string, upstream?: string, upstream_gone = false): RefInfo => ({
  kind: 'local',
  name,
  full_name: `refs/heads/${name}`,
  target: 'a',
  is_head: false,
  upstream,
  ahead: 0,
  behind: 0,
  upstream_gone,
});

describe('branches sem PR', () => {
  it('só as enviadas, fora as principais e as que já têm PR', () => {
    const out = branchesWithoutPull(
      [
        ref('main', 'origin/main'),
        ref('feature/a', 'origin/feature/a'),
        ref('feature/b', 'origin/feature/b'),
        ref('local-only'),
        ref('velha', 'origin/velha', true),
      ],
      ['feature/b'],
    );
    expect(out.map((r) => r.name)).toEqual(['feature/a']);
  });
});
