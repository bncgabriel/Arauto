import { globToRegex, identityOf, newProfile, profileFor, signOf } from './profiles';

describe('perfis', () => {
  it('converte padrões de pasta', () => {
    expect(globToRegex('~/trabalho/**').test('~/trabalho')).toBe(true);
    expect(globToRegex('~/trabalho/**').test('~/trabalho/a/b')).toBe(true);
    expect(globToRegex('~/trabalho/**').test('~/trabalhos/a')).toBe(false);
    expect(globToRegex('~/projetos/*').test('~/projetos/a')).toBe(true);
    expect(globToRegex('~/projetos/*').test('~/projetos/a/b')).toBe(false);
    expect(globToRegex('/srv/repos').test('/srv/repos/x')).toBe(true);
    expect(globToRegex('~/a.b/**').test('~/aXb/c')).toBe(false);
  });

  it('acha o perfil pela pasta do repositório', () => {
    const trabalho = { ...newProfile('Trabalho'), folders: '~/trabalho/**' };
    const pessoal = { ...newProfile('Pessoal'), folders: '~/projetos/**\n/srv/git' };
    const list = [trabalho, pessoal];
    expect(profileFor(list, '/home/ana/trabalho/api')?.name).toBe('Trabalho');
    expect(profileFor(list, '/home/ana/projetos/site')?.name).toBe('Pessoal');
    expect(profileFor(list, '/srv/git/x')?.name).toBe('Pessoal');
    expect(profileFor(list, '/home/ana/outros/x')).toBeUndefined();
  });

  it('monta a identidade só com autor completo', () => {
    const p = {
      ...newProfile(),
      authorName: ' Ana ',
      authorEmail: 'a@b.dev',
      signFormat: 'ssh' as const,
    };
    expect(identityOf(p)).toEqual({
      name: 'Ana',
      email: 'a@b.dev',
      sign_format: 'ssh',
      signing_key: undefined,
    });
    expect(identityOf({ ...p, authorEmail: '' })).toBeUndefined();
    expect(signOf({ ...p, sign: 'always' })).toBe(true);
    expect(signOf({ ...p, sign: 'never' })).toBe(false);
    expect(signOf(p)).toBeUndefined();
  });
});
