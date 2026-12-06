import { joinMessage, splitMessage } from './changes-panel';

describe('mensagem do commit', () => {
  it('separa resumo e descrição', () => {
    expect(splitMessage('feat: x\n\ncorpo\nlinha 2\n')).toEqual({
      summary: 'feat: x',
      body: 'corpo\nlinha 2',
    });
    expect(splitMessage('só resumo')).toEqual({ summary: 'só resumo', body: '' });
  });

  it('junta com a linha em branco que o git espera', () => {
    expect(joinMessage(' feat: x ', ' corpo ')).toBe('feat: x\n\ncorpo');
    expect(joinMessage('feat: x', '  ')).toBe('feat: x');
  });
});
