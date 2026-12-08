import type { CommitIdentity } from '../ipc/bindings/CommitIdentity';
import { shortPath } from '../ui/format';

/** Perfil: quem assina os commits nos repositórios de certas pastas. */
export interface Profile {
  id: string;
  name: string;
  authorName: string;
  authorEmail: string;
  /** '' segue a config do repositório. */
  signFormat: '' | 'ssh' | 'openpgp' | 'x509';
  signingKey: string;
  /** Assinar sempre, nunca, ou seguir a config. */
  sign: 'config' | 'always' | 'never';
  /** Pastas onde o perfil ativa sozinho, uma por linha (`~/trabalho/**`). */
  folders: string;
}

export function newProfile(name = 'Novo perfil'): Profile {
  return {
    id: crypto.randomUUID(),
    name,
    authorName: '',
    authorEmail: '',
    signFormat: '',
    signingKey: '',
    sign: 'config',
    folders: '',
  };
}

function escape(text: string): string {
  return text.replace(/[.+^${}()|[\]\\]/g, '\\$&');
}

/** `~/trabalho/**` → regex. `**` atravessa pastas, `*` e `?` não. Pasta sem curinga inclui as de dentro. */
export function globToRegex(glob: string): RegExp {
  let g = glob.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  if (!/[*?]/.test(g)) g += '/**';
  let out = '';
  for (let i = 0; i < g.length; i++) {
    const c = g[i];
    if (c === '*' && g[i + 1] === '*') {
      // "/**" no fim também casa a própria pasta.
      if (g[i + 2] === undefined && out.endsWith('/')) {
        out = out.slice(0, -1) + '(?:/.*)?';
      } else {
        out += '.*';
      }
      i++;
      if (g[i + 1] === '/') i++;
    } else if (c === '*') out += '[^/]*';
    else if (c === '?') out += '[^/]';
    else out += escape(c);
  }
  return new RegExp(`^${out}$`);
}

/** Primeiro perfil cuja pasta casa com o repositório. */
export function profileFor(profiles: readonly Profile[], repoPath: string): Profile | undefined {
  const paths = [repoPath.replace(/\\/g, '/'), shortPath(repoPath).replace(/\\/g, '/')];
  return profiles.find((p) =>
    p.folders
      .split(/\n|,/)
      .map((f) => f.trim())
      .filter(Boolean)
      .some((f) => {
        const re = globToRegex(f);
        return paths.some((x) => re.test(x));
      }),
  );
}

/** Identidade para o commit, se o perfil tiver autor completo. */
export function identityOf(p: Profile | undefined): CommitIdentity | undefined {
  if (!p || !p.authorName.trim() || !p.authorEmail.trim()) return undefined;
  return {
    name: p.authorName.trim(),
    email: p.authorEmail.trim(),
    sign_format: p.signFormat || undefined,
    signing_key: p.signingKey.trim() || undefined,
  };
}

/** Escolha de assinatura do perfil (`undefined` segue a config). */
export function signOf(p: Profile | undefined): boolean | undefined {
  if (p?.sign === 'always') return true;
  if (p?.sign === 'never') return false;
  return undefined;
}
