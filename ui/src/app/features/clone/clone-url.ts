/** Endereço colado no "Clonar por URL", já entendido. */
export interface CloneTarget {
  /** URL entregue ao `git clone`. */
  url: string;
  /** `github.com`, `gitlab.com`, `git.empresa.dev`… */
  host?: string;
  /** `dono/repo`, quando dá para saber. */
  path?: string;
  /** Branch tirada de um link do navegador (`/tree/main/...`). */
  branch?: string;
}

const NAME = /^[\w.-]+$/;

function hostLabel(host: string): string {
  if (host === 'github.com') return 'GitHub.com';
  if (host === 'gitlab.com') return 'GitLab.com';
  return host;
}

/** Frase "Reconhecido: …" para mostrar embaixo do campo. */
export function describeTarget(t: CloneTarget): string | undefined {
  if (!t.host || !t.path) return undefined;
  const branch = t.branch ? `, branch ${t.branch}` : '';
  return `${t.path} no ${hostLabel(t.host)}${branch}`;
}

/**
 * Aceita link do navegador (com `/tree/<branch>/…`, `/blob/…`, `/-/tree/…`),
 * `https://`, `git@host:dono/repo`, `ssh://` ou só `dono/repo` (GitHub).
 */
export function parseCloneInput(text: string): CloneTarget | undefined {
  const input = text.trim();
  if (!input) return undefined;

  // dono/repo
  const short = /^([\w.-]+)\/([\w.-]+?)(?:\.git)?$/.exec(input);
  if (short && !input.includes(':')) {
    const path = `${short[1]}/${short[2]}`;
    return { url: `https://github.com/${path}.git`, host: 'github.com', path };
  }

  // git@host:dono/repo(.git)
  const scp = /^[\w.-]+@([\w.-]+):(.+?)(?:\.git)?\/?$/.exec(input);
  if (scp) return { url: input, host: scp[1], path: scp[2] };

  let parsed: URL;
  try {
    parsed = new URL(input);
  } catch {
    return { url: input };
  }
  const host = parsed.hostname;
  const parts = parsed.pathname.split('/').filter(Boolean);
  if (parsed.protocol === 'ssh:' || parsed.protocol === 'git:' || parsed.protocol === 'file:') {
    const path = parts.join('/').replace(/\.git$/, '') || undefined;
    return { url: input, host: host || undefined, path };
  }
  if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') return { url: input };

  // Link de página: tudo depois de /tree, /blob, /-/… não é o repositório.
  const cut = parts.findIndex(
    (p, i) => i >= 2 && ['tree', 'blob', 'commit', 'pull', '-'].includes(p),
  );
  const repoParts = cut < 0 ? parts : parts.slice(0, cut);
  if (repoParts.length < 2 || !repoParts.every((p) => NAME.test(p))) return { url: input };
  const rest = cut < 0 ? [] : parts.slice(cut);
  if (rest[0] === '-') rest.shift();
  const branch = (rest[0] === 'tree' || rest[0] === 'blob') && rest[1] ? rest[1] : undefined;
  const path = repoParts.join('/').replace(/\.git$/, '');
  const auth = parsed.username ? `${parsed.username}@` : '';
  const port = parsed.port ? `:${parsed.port}` : '';
  return {
    url: `${parsed.protocol}//${auth}${host}${port}/${path}.git`,
    host,
    path,
    branch,
  };
}

/** Fases do clone, na ordem em que o git as mostra. */
export type ClonePhase = 'connect' | 'receive' | 'resolve' | 'checkout' | 'lfs';

export interface CloneProgress {
  phase: ClonePhase;
  /** Porcentagem da fase atual. */
  percent?: number;
  /** "182.00 MiB" já recebidos. */
  received?: string;
  /** "12.00 MiB/s". */
  speed?: string;
}

const PHASES: [RegExp, ClonePhase][] = [
  [/^Receiving objects/, 'receive'],
  [/^Resolving deltas/, 'resolve'],
  [/^(Updating files|Checking out files)/, 'checkout'],
  [/^Filtering content/, 'lfs'],
  [/^(remote: |Cloning into)/, 'connect'],
];

/** Lê uma linha de progresso do `git clone --progress`. */
export function parseCloneProgress(line: string | undefined): CloneProgress | undefined {
  if (!line) return undefined;
  const text = line.trim();
  const hit = PHASES.find(([re]) => re.test(text));
  if (!hit) return undefined;
  const out: CloneProgress = { phase: hit[1] };
  if (hit[1] !== 'connect') {
    const pct = /(\d{1,3})%/.exec(text);
    if (pct) out.percent = Number(pct[1]);
  }
  const size = /,\s*([\d.]+ [KMGT]?i?B)\s*\|\s*([\d.]+ [KMGT]?i?B\/s)/.exec(text);
  if (size) {
    out.received = size[1];
    out.speed = size[2];
  }
  return out;
}

/** Porcentagem geral: receber pesa 80%, o resto se divide no fim. */
export function overallPercent(p: CloneProgress | undefined): number {
  if (!p) return 0;
  const pct = (p.percent ?? 0) / 100;
  switch (p.phase) {
    case 'connect':
      return 2;
    case 'receive':
      return Math.round(2 + pct * 78);
    case 'resolve':
      return Math.round(80 + pct * 10);
    case 'checkout':
      return Math.round(90 + pct * 8);
    case 'lfs':
      return Math.round(98 + pct * 2);
  }
}
