import { titleFromBranch } from './new-pull';

describe('título do PR pela branch', () => {
  it('usa o fim da branch, com a chave do projeto', () => {
    expect(titleFromBranch('feature/ARAUTO-31')).toBe('ARAUTO-31');
    expect(titleFromBranch('docs/19-traduzir-mensagens')).toBe('19 traduzir mensagens');
    expect(titleFromBranch('fix/ARAUTO-7-corrige-login')).toBe('ARAUTO-7 corrige login');
    expect(titleFromBranch('ajuste_rapido')).toBe('Ajuste rapido');
  });
});
