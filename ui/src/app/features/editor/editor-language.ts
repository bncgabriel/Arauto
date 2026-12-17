/** Identificador de linguagem; `cm-languages.ts` sabe carregar cada um. */
export type EditorLanguage = string;

const BY_EXTENSION: Record<string, EditorLanguage> = {
  js: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  jsx: 'jsx',
  ts: 'typescript',
  mts: 'typescript',
  cts: 'typescript',
  tsx: 'tsx',
  json: 'json',
  jsonc: 'json',
  html: 'html',
  htm: 'html',
  css: 'css',
  md: 'markdown',
  markdown: 'markdown',
  rs: 'rust',
  py: 'python',
  yml: 'yaml',
  yaml: 'yaml',
  toml: 'toml',
  sh: 'shell',
  bash: 'shell',
  zsh: 'shell',
  go: 'go',
  java: 'java',
  c: 'cpp',
  h: 'cpp',
  cc: 'cpp',
  cpp: 'cpp',
  hpp: 'cpp',
  sql: 'sql',
  xml: 'xml',
  svg: 'xml',
  php: 'php',
};

const BY_NAME: Record<string, EditorLanguage> = {
  'cargo.lock': 'toml',
  '.bashrc': 'shell',
  '.zshrc': 'shell',
  '.profile': 'shell',
};

/** Linguagem do arquivo pelo nome (extensão ou nome exato), sem distinguir maiúsculas. */
export function languageFor(path: string): EditorLanguage | undefined {
  const name = (path.split('/').pop() ?? '').toLowerCase();
  const exact = BY_NAME[name];
  if (exact) return exact;
  const dot = name.lastIndexOf('.');
  return dot > 0 ? BY_EXTENSION[name.slice(dot + 1)] : undefined;
}
