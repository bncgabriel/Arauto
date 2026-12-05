import { avatarUrl, initials } from './avatars';

describe('avatars', () => {
  it('usa o id do email noreply do GitHub', () => {
    expect(avatarUrl('123+octo@users.noreply.github.com', 64)).toBe(
      'https://avatars.githubusercontent.com/u/123?s=64',
    );
    expect(avatarUrl(' Ana@Exemplo.org ', 32)).toBe(
      'https://avatars.githubusercontent.com/u/e?email=ana%40exemplo.org&s=32',
    );
    expect(avatarUrl('sem-arroba', 32)).toBeUndefined();
  });

  it('gera iniciais', () => {
    expect(initials('Ana Maria Souza')).toBe('AS');
    expect(initials('bncgabriel')).toBe('B');
    expect(initials('  ')).toBe('?');
  });
});
