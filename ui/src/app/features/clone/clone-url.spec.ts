import { describeTarget, overallPercent, parseCloneInput, parseCloneProgress } from './clone-url';

describe('parseCloneInput', () => {
  it('entende link do navegador com branch', () => {
    const t = parseCloneInput('https://github.com/arauto-app/arauto/tree/main/src-tauri');
    expect(t).toEqual({
      url: 'https://github.com/arauto-app/arauto.git',
      host: 'github.com',
      path: 'arauto-app/arauto',
      branch: 'main',
    });
    expect(describeTarget(t!)).toBe('arauto-app/arauto no GitHub.com, branch main');
  });

  it('entende links do GitLab com subgrupo e /-/', () => {
    const t = parseCloneInput('https://git.empresa.dev/time/infra/deploy/-/tree/develop');
    expect(t?.url).toBe('https://git.empresa.dev/time/infra/deploy.git');
    expect(t?.branch).toBe('develop');
    expect(describeTarget(t!)).toBe('time/infra/deploy no git.empresa.dev, branch develop');
  });

  it('aceita dono/repo, scp e ssh', () => {
    expect(parseCloneInput('octo/app')?.url).toBe('https://github.com/octo/app.git');
    expect(parseCloneInput('git@github.com:octo/app.git')).toEqual({
      url: 'git@github.com:octo/app.git',
      host: 'github.com',
      path: 'octo/app',
    });
    expect(parseCloneInput('ssh://git@host:2222/x/y.git')?.path).toBe('x/y');
  });

  it('mantém o que não reconhece', () => {
    expect(parseCloneInput('/caminho/local')).toEqual({ url: '/caminho/local' });
    expect(parseCloneInput('  ')).toBeUndefined();
  });
});

describe('parseCloneProgress', () => {
  it('lê porcentagem, tamanho e velocidade', () => {
    expect(
      parseCloneProgress('Receiving objects:  64% (1234/1928), 182.00 MiB | 12.00 MiB/s'),
    ).toEqual({ phase: 'receive', percent: 64, received: '182.00 MiB', speed: '12.00 MiB/s' });
    expect(parseCloneProgress('Resolving deltas: 100% (10/10), done.')?.phase).toBe('resolve');
    expect(parseCloneProgress("Cloning into 'x'...")?.phase).toBe('connect');
    expect(parseCloneProgress('qualquer coisa')).toBeUndefined();
  });

  it('calcula a porcentagem geral', () => {
    expect(overallPercent({ phase: 'receive', percent: 50 })).toBe(41);
    expect(overallPercent({ phase: 'checkout', percent: 100 })).toBe(98);
  });
});
