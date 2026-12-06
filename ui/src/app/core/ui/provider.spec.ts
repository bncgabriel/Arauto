import { asProviderKind, githubKind } from './provider';

describe('provedor', () => {
  it('separa o github.com das instâncias próprias', () => {
    expect(githubKind('github.com')).toBe('github');
    expect(githubKind('github.empresa.com')).toBe('github-server');
  });

  it('migra o texto antigo dos recentes', () => {
    expect(asProviderKind('GitHub.com')).toBe('github');
    expect(asProviderKind('gitlab-server')).toBe('gitlab-server');
    expect(asProviderKind('outro')).toBeUndefined();
    expect(asProviderKind(3)).toBeUndefined();
  });
});
