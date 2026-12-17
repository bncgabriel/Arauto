import { lfsActions, suggestLfsPattern } from './lfs';

describe('suggestLfsPattern', () => {
  it('sugere a extensão', () => {
    expect(suggestLfsPattern('design/logo.psd')).toBe('*.psd');
    expect(suggestLfsPattern('a.tar.gz')).toBe('*.gz');
  });

  it('sem extensão ou arquivo oculto, usa o caminho', () => {
    expect(suggestLfsPattern('dados/modelo')).toBe('dados/modelo');
    expect(suggestLfsPattern('.env')).toBe('.env');
    expect(suggestLfsPattern('pasta/.env')).toBe('pasta/.env');
    expect(suggestLfsPattern('termina.')).toBe('termina.');
  });
});

describe('lfsActions', () => {
  it('sem LFS instalado não há ações', () => {
    expect(lfsActions(false, true)).toEqual([]);
    expect(lfsActions(false, false)).toEqual([]);
  });

  it('com LFS: baixar sempre; rastrear só se ainda não casa', () => {
    expect(lfsActions(true, true)).toEqual(['pull']);
    expect(lfsActions(true, false)).toEqual(['pull', 'track']);
  });
});
