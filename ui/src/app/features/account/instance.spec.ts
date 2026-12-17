import type { Instance } from '../../core/ipc/bindings/Instance';
import { canConnect, instanceLabel, looksLikeInstanceInput, providerKindOf } from './instance';

const caps = {
  draft: true,
  auto_merge: true,
  merge_after: false,
  reviewers_teams: true,
  device_flow: false,
};

function inst(partial: Partial<Instance>): Instance {
  return { kind: 'ghes', host: 'h.dev', capabilities: caps, ...partial };
}

describe('detecção de instância', () => {
  it('só detecta o que parece endereço', () => {
    expect(looksLikeInstanceInput('')).toBe(false);
    expect(looksLikeInstanceInput('   ')).toBe(false);
    expect(looksLikeInstanceInput('abc')).toBe(false);
    expect(looksLikeInstanceInput('a b.com')).toBe(false);
    expect(looksLikeInstanceInput('git.empresa.com')).toBe(true);
    expect(looksLikeInstanceInput('https://git.empresa.com/grupo/repo')).toBe(true);
    expect(looksLikeInstanceInput('git@git.empresa.com:grupo/repo.git')).toBe(true);
    expect(looksLikeInstanceInput('localhost:8080')).toBe(true);
  });

  it('descreve cada tipo de instância', () => {
    expect(instanceLabel(inst({ kind: 'ghes', version: '3.19.1' }))).toBe(
      'GitHub Enterprise Server 3.19.1',
    );
    expect(instanceLabel(inst({ kind: 'ghes' }))).toBe('GitHub Enterprise Server');
    expect(instanceLabel(inst({ kind: 'ghe_com', host: 'acme.ghe.com' }))).toBe(
      'GitHub Enterprise Cloud (acme.ghe.com)',
    );
    expect(instanceLabel(inst({ kind: 'github_com' }))).toBe('GitHub');
    expect(instanceLabel(inst({ kind: 'gitlab_com' }))).toBe('GitLab.com');
    expect(instanceLabel(inst({ kind: 'gitlab_self_managed', version: '17.8.1-ee' }))).toBe(
      'GitLab 17.8.1-ee',
    );
    expect(instanceLabel(inst({ kind: 'gitlab_self_managed' }))).toBe('GitLab Self-Managed');
    expect(instanceLabel(inst({ kind: 'unknown', message: 'Tempo esgotado' }))).toBe(
      'Tempo esgotado',
    );
    expect(instanceLabel(inst({ kind: 'unknown' }))).toBe('Endereço não reconhecido');
  });

  it('escolhe o ícone do provedor', () => {
    expect(providerKindOf(inst({ kind: 'github_com' }))).toBe('github');
    expect(providerKindOf(inst({ kind: 'ghes' }))).toBe('github-server');
    expect(providerKindOf(inst({ kind: 'ghe_com' }))).toBe('github-server');
    expect(providerKindOf(inst({ kind: 'gitlab_com' }))).toBe('gitlab');
    expect(providerKindOf(inst({ kind: 'gitlab_self_managed' }))).toBe('gitlab-server');
    expect(providerKindOf(inst({ kind: 'unknown' }))).toBeUndefined();
  });

  it('barra só o GitLab; host não reconhecido ainda aceita token', () => {
    expect(canConnect(inst({ kind: 'ghes', provider: 'github' }))).toBe(true);
    expect(canConnect(inst({ kind: 'ghe_com', provider: 'github' }))).toBe(true);
    expect(canConnect(inst({ kind: 'gitlab_com', provider: 'gitlab' }))).toBe(false);
    expect(canConnect(inst({ kind: 'unknown', message: 'Tempo esgotado' }))).toBe(true);
    expect(canConnect(inst({ kind: 'unknown', host: '' }))).toBe(false);
    expect(canConnect(undefined)).toBe(false);
  });
});
