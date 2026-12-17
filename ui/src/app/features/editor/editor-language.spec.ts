import { languageFor } from './editor-language';

describe('languageFor', () => {
  it('reconhece pela extensão, sem distinguir maiúsculas', () => {
    expect(languageFor('src/main.rs')).toBe('rust');
    expect(languageFor('a/b/App.TS')).toBe('typescript');
    expect(languageFor('x.tsx')).toBe('tsx');
    expect(languageFor('x.js')).toBe('javascript');
    expect(languageFor('x.jsx')).toBe('jsx');
    expect(languageFor('x.mjs')).toBe('javascript');
    expect(languageFor('x.json')).toBe('json');
    expect(languageFor('x.html')).toBe('html');
    expect(languageFor('x.css')).toBe('css');
    expect(languageFor('README.md')).toBe('markdown');
    expect(languageFor('x.py')).toBe('python');
    expect(languageFor('x.yml')).toBe('yaml');
    expect(languageFor('x.yaml')).toBe('yaml');
    expect(languageFor('x.toml')).toBe('toml');
    expect(languageFor('x.sh')).toBe('shell');
    expect(languageFor('x.go')).toBe('go');
    expect(languageFor('x.java')).toBe('java');
    expect(languageFor('x.c')).toBe('cpp');
    expect(languageFor('x.hpp')).toBe('cpp');
    expect(languageFor('x.sql')).toBe('sql');
    expect(languageFor('x.xml')).toBe('xml');
    expect(languageFor('x.php')).toBe('php');
  });

  it('reconhece nomes exatos', () => {
    expect(languageFor('Cargo.lock')).toBe('toml');
    expect(languageFor('sub/.bashrc')).toBe('shell');
  });

  it('devolve undefined quando não conhece', () => {
    expect(languageFor('LICENSE')).toBeUndefined();
    expect(languageFor('x.desconhecido')).toBeUndefined();
    expect(languageFor('.gitignore')).toBeUndefined();
    expect(languageFor('pasta.rs/arquivo')).toBeUndefined();
  });
});
