import { isRestricted, trustedEntry } from './trust';

describe('isRestricted', () => {
  it('só há restrição com repositório aberto e não confiável', () => {
    expect(isRestricted(undefined)).toBe(false);
    expect(isRestricted({ trusted: true })).toBe(false);
    expect(isRestricted({ trusted: false })).toBe(true);
  });
});

describe('trustedEntry', () => {
  it('separa nome e pasta no Linux', () => {
    expect(trustedEntry('/home/ana/projetos/arauto')).toEqual({
      name: 'arauto',
      parent: '/home/ana/projetos',
    });
  });

  it('separa nome e pasta no Windows', () => {
    expect(trustedEntry('C:\\Users\\ana\\arauto')).toEqual({
      name: 'arauto',
      parent: 'C:\\Users\\ana',
    });
  });

  it('ignora barra no fim e aceita a raiz', () => {
    expect(trustedEntry('/home/ana/arauto/')).toEqual({ name: 'arauto', parent: '/home/ana' });
    expect(trustedEntry('/')).toEqual({ name: '/', parent: '' });
  });
});
