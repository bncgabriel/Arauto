import type { GraphFilter } from '../ipc/bindings/GraphFilter';
import {
  emptyGraphFilter,
  graphFilterKey,
  isFilterActive,
  isVisible,
  isolateOnly,
  loadGraphFilter,
  parseGraphFilter,
  pruneFilter,
  saveGraphFilter,
  serializeGraphFilter,
  toggleVisible,
} from './graph-filter';

/** Storage mínimo em memória. */
function memory(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (k) => data.get(k) ?? null,
    key: (i) => [...data.keys()][i] ?? null,
    removeItem: (k) => void data.delete(k),
    setItem: (k, v) => void data.set(k, v),
  };
}

const f = (hidden: string[] = [], isolated: string[] = []): GraphFilter => ({ hidden, isolated });

describe('filtro do grafo: persistência por repositório', () => {
  it('serializa e lê de volta', () => {
    const filter = f(['feature', 'origin/dev'], ['main']);
    expect(parseGraphFilter(serializeGraphFilter(filter))).toEqual(filter);
  });

  it('guarda uma chave por caminho, sem misturar repositórios', () => {
    const storage = memory();
    saveGraphFilter(storage, '/a', f(['x']));
    saveGraphFilter(storage, '/b', f([], ['y']));
    expect(graphFilterKey('/a')).not.toBe(graphFilterKey('/b'));
    expect(loadGraphFilter(storage, '/a')).toEqual(f(['x']));
    expect(loadGraphFilter(storage, '/b')).toEqual(f([], ['y']));
    expect(loadGraphFilter(storage, '/c')).toEqual(emptyGraphFilter());
  });

  it('filtro vazio apaga a chave', () => {
    const storage = memory();
    saveGraphFilter(storage, '/a', f(['x']));
    saveGraphFilter(storage, '/a', emptyGraphFilter());
    expect(storage.getItem(graphFilterKey('/a'))).toBeNull();
    expect(storage.length).toBe(0);
  });

  it('lixo no armazenamento vira filtro vazio', () => {
    for (const raw of [
      null,
      '',
      'não é json',
      '42',
      '[]',
      '{"hidden":"x"}',
      '{"hidden":[1,null]}',
    ]) {
      expect(parseGraphFilter(raw)).toEqual(emptyGraphFilter());
    }
    // Campo bom é mantido; item que não é texto é descartado.
    expect(parseGraphFilter('{"hidden":["a",1],"isolated":["b"]}')).toEqual(f(['a'], ['b']));
  });

  it('só está ativo com algo escondido ou isolado', () => {
    expect(isFilterActive(emptyGraphFilter())).toBe(false);
    expect(isFilterActive(f(['a']))).toBe(true);
    expect(isFilterActive(f([], ['a']))).toBe(true);
  });
});

describe('filtro do grafo: ações', () => {
  it('oculta e volta a mostrar', () => {
    const hidden = toggleVisible(emptyGraphFilter(), 'feature', 'main');
    expect(hidden.blocked).toBeUndefined();
    expect(hidden.filter).toEqual(f(['feature']));
    expect(isVisible(hidden.filter, 'feature')).toBe(false);
    expect(isVisible(hidden.filter, 'main')).toBe(true);

    const back = toggleVisible(hidden.filter, 'feature', 'main');
    expect(back.filter).toEqual(emptyGraphFilter());
    expect(isVisible(back.filter, 'feature')).toBe(true);
  });

  it('a branch atual não entra em hidden e devolve aviso', () => {
    const start = f(['feature']);
    const r = toggleVisible(start, 'main', 'main');
    expect(r.filter).toEqual(start);
    expect(r.blocked).toMatch(/branch atual/i);
    // Com HEAD solto não há branch atual a proteger.
    expect(toggleVisible(emptyGraphFilter(), 'main', undefined).filter).toEqual(f(['main']));
  });

  it('com isolamento, alterna a presença em isolated; tirar a última mostra tudo', () => {
    const isolated = isolateOnly(f(['x']), 'main');
    expect(isolated).toEqual(f([], ['main']));
    expect(isVisible(isolated, 'main')).toBe(true);
    expect(isVisible(isolated, 'feature')).toBe(false);

    const more = toggleVisible(isolated, 'feature', 'main');
    expect(more.filter).toEqual(f([], ['main', 'feature']));
    expect(isVisible(more.filter, 'feature')).toBe(true);

    const fewer = toggleVisible(more.filter, 'main', 'main');
    expect(fewer.blocked).toBeUndefined();
    expect(fewer.filter).toEqual(f([], ['feature']));
    expect(toggleVisible(fewer.filter, 'feature', 'main').filter).toEqual(emptyGraphFilter());
  });

  it('"mostrar só esta" troca o filtro todo, sem repetir nome', () => {
    expect(isolateOnly(f(['a', 'b'], ['c']), 'main')).toEqual(f([], ['main']));
  });

  it('esquece nomes de branches que não existem mais', () => {
    const filter = f(['velha', 'feature'], ['sumiu', 'main']);
    expect(pruneFilter(filter, ['main', 'feature', 'origin/main'])).toEqual(
      f(['feature'], ['main']),
    );
    // Sem mudança, devolve o mesmo objeto (não dispara reaplicação).
    const same = f(['feature']);
    expect(pruneFilter(same, ['feature'])).toBe(same);
  });
});
