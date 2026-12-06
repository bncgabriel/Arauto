import { relativeDay, shortPath } from './format';

describe('formatação', () => {
  it('abrevia a pasta pessoal', () => {
    expect(shortPath('/home/ana/projetos/x')).toBe('~/projetos/x');
    expect(shortPath('/home/ana')).toBe('~');
    expect(shortPath('/srv/repo')).toBe('/srv/repo');
  });

  it('dia relativo', () => {
    const now = new Date(2026, 11, 6, 10);
    expect(relativeDay(new Date(2026, 11, 6, 1).getTime(), now)).toBe('hoje');
    expect(relativeDay(new Date(2026, 11, 5, 23).getTime(), now)).toBe('ontem');
    expect(relativeDay(new Date(2026, 11, 3, 10).getTime(), now)).toBe('há 3 dias');
  });
});
