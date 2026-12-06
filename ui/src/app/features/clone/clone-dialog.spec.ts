import { repoNameFromUrl } from './clone-dialog';

describe('repoNameFromUrl', () => {
  it('tira o .git e pega o último trecho', () => {
    expect(repoNameFromUrl('https://github.com/a/projeto.git')).toBe('projeto');
    expect(repoNameFromUrl('git@github.com:a/b.git')).toBe('b');
    expect(repoNameFromUrl('https://gitlab.com/g/sub/repo/')).toBe('repo');
    expect(repoNameFromUrl('')).toBe('');
  });
});
