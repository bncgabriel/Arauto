import { match } from './palette-match';

describe('match da palette', () => {
  it('prefere ocorrência contínua e destaca', () => {
    const m = match('fix/info-de-versao', 'inf');
    expect(m?.score).toBe(4);
    expect(m?.parts).toEqual([
      { text: 'fix/', hit: false },
      { text: 'inf', hit: true },
      { text: 'o-de-versao', hit: false },
    ]);
  });

  it('ignora acentos e maiúsculas', () => {
    expect(match('Exibir informações', 'INFORMACOES')).toBeDefined();
  });

  it('aceita letras em ordem, com pontuação pior', () => {
    const m = match('feature/forge-pr-form', 'fpf');
    expect(m && m.score >= 100).toBe(true);
    expect(
      m?.parts
        .filter((p) => p.hit)
        .map((p) => p.text)
        .join(''),
    ).toBe('fpf');
  });

  it('recusa quando falta letra', () => {
    expect(match('main', 'xyz')).toBeUndefined();
  });
});
