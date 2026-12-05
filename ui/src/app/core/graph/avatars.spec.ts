import { TestBed } from '@angular/core/testing';

import { AvatarCache, avatarUrl, initials } from './avatars';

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

  it('só busca fotos depois que a pessoa aceita', () => {
    localStorage.removeItem('arauto.avatars');
    const cache = TestBed.inject(AvatarCache);
    expect(cache.choice()).toBeUndefined();
    expect(cache.url('ana@exemplo.org')).toBeUndefined();
    cache.choose(true);
    expect(cache.url('ana@exemplo.org')).toContain('avatars.githubusercontent.com');
    cache.markFailed('ANA@exemplo.org');
    expect(cache.url('ana@exemplo.org')).toBeUndefined();
    cache.choose(false);
    expect(localStorage.getItem('arauto.avatars')).toBe('off');
    localStorage.removeItem('arauto.avatars');
  });
});
