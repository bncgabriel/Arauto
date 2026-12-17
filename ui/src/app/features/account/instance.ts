import type { Instance } from '../../core/ipc/bindings/Instance';
import type { ProviderKind } from '../../core/ui/provider';

/** O texto parece um endereço que vale a pena sondar (host, URL ou remoto git)? */
export function looksLikeInstanceInput(text: string): boolean {
  const t = text.trim();
  if (!t || /\s/.test(t)) return false;
  return t.includes('.') || t.includes('/') || t.includes(':') || t.includes('@');
}

/** Nome da instância reconhecida, ou a razão de não ter sido. */
export function instanceLabel(i: Instance): string {
  const v = i.version ? ` ${i.version}` : '';
  switch (i.kind) {
    case 'github_com':
      return 'GitHub';
    case 'ghe_com':
      return `GitHub Enterprise Cloud (${i.host})`;
    case 'ghes':
      return `GitHub Enterprise Server${v}`;
    case 'gitlab_com':
      return 'GitLab.com';
    case 'gitlab_self_managed':
      return i.version ? `GitLab${v}` : 'GitLab Self-Managed';
    case 'unknown':
      return i.message || 'Endereço não reconhecido';
  }
}

/** Ícone do provedor; `undefined` quando a instância não foi reconhecida. */
export function providerKindOf(i: Instance): ProviderKind | undefined {
  switch (i.kind) {
    case 'github_com':
      return 'github';
    case 'ghe_com':
    case 'ghes':
      return 'github-server';
    case 'gitlab_com':
      return 'gitlab';
    case 'gitlab_self_managed':
      return 'gitlab-server';
    case 'unknown':
      return undefined;
  }
}

/**
 * Dá para tentar entrar? Só o GitLab é barrado (o login dele chega depois). Host
 * não reconhecido ainda aceita token: há GHES atrás de gateway que esconde o
 * `/meta`, e o `forge_login` mostra o erro de verdade.
 */
export function canConnect(i: Instance | undefined): boolean {
  return !!i && i.host !== '' && i.provider !== 'gitlab';
}
