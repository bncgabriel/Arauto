import type { RefInfo } from '../ipc/bindings/RefInfo';
import { branchNameError, defaultStart } from './branch-name';

const ref = (kind: RefInfo['kind'], name: string, is_head = false): RefInfo => ({
  kind,
  name,
  full_name: name,
  target: 'a',
  is_head,
  ahead: 0,
  behind: 0,
  upstream_gone: false,
});

describe('nome de branch', () => {
  it('recusa nomes que o git não aceita ou que já existem', () => {
    expect(branchNameError('feature/ARAUTO-31', [])).toBe('');
    expect(branchNameError('a b', [])).not.toBe('');
    expect(branchNameError('a..b', [])).not.toBe('');
    expect(branchNameError('main', [ref('local', 'main')])).not.toBe('');
  });

  it('parte da principal do remoto ou da branch atual', () => {
    expect(defaultStart([ref('remote', 'origin/main'), ref('local', 'x', true)])).toBe(
      'origin/main',
    );
    expect(defaultStart([ref('remote', 'up/master')], 'up')).toBe('up/master');
    expect(defaultStart([ref('local', 'dev', true)])).toBe('dev');
  });
});
