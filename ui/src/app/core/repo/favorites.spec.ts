import { TestBed } from '@angular/core/testing';

import { RepoStore } from './repo.store';
import {
  FavoritesStore,
  paletteRepos,
  readFavorites,
  toggleFavorite,
  withoutFavorites,
  type FavoriteRepo,
} from './favorites';

const a: FavoriteRepo = { path: '/r/a', name: 'a' };
const b: FavoriteRepo = { path: '/r/b', name: 'b' };
const c: FavoriteRepo = { path: '/r/c', name: 'c' };
const KEY = 'arauto.favoriteRepos';

describe('favoritos', () => {
  it('alterna: acrescenta no fim e remove quando o caminho já está', () => {
    expect(toggleFavorite([], a)).toEqual([a]);
    expect(toggleFavorite([a], a)).toEqual([]);
  });

  it('mantém a ordem dos demais ao alternar', () => {
    const list = [a, b, c];
    const withoutB = toggleFavorite(list, b);
    expect(withoutB).toEqual([a, c]);
    expect(toggleFavorite(withoutB, b)).toEqual([a, c, b]);
  });

  it('não muda a lista de entrada', () => {
    const list = [a];
    toggleFavorite(list, b);
    expect(list).toEqual([a]);
  });

  it('lê JSON ausente, inválido ou de outro formato como lista vazia', () => {
    expect(readFavorites(null)).toEqual([]);
    expect(readFavorites('não é json')).toEqual([]);
    expect(readFavorites('{"x":1}')).toEqual([]);
  });

  it('descarta itens inválidos e deduplica por caminho (mantém a primeira)', () => {
    const raw = JSON.stringify([
      a,
      { path: 1, name: 'x' },
      null,
      { name: 'sem caminho' },
      { path: '/r/a', name: 'outro nome' },
      b,
    ]);
    expect(readFavorites(raw)).toEqual([a, b]);
  });

  it('tira os favoritos da lista de recentes, mantendo a ordem', () => {
    const recents = [
      { path: '/r/c', openedAt: 3 },
      { path: '/r/a', openedAt: 2 },
      { path: '/r/z', openedAt: 1 },
    ];
    expect(withoutFavorites(recents, [a])).toEqual([
      { path: '/r/c', openedAt: 3 },
      { path: '/r/z', openedAt: 1 },
    ]);
  });

  it('palette: favoritos primeiro; recentes sem favoritos nem abas abertas', () => {
    const tabs = [{ path: '/r/c', name: 'c' }];
    const recent = [
      { path: '/r/a', name: 'a' },
      { path: '/r/c', name: 'c' },
      { path: '/r/z', name: 'z' },
    ];
    const out = paletteRepos(tabs, recent, [b, a]);
    expect(out.favorites).toEqual([b, a]);
    expect(out.tabs).toEqual(tabs);
    expect(out.recent).toEqual([{ path: '/r/z', name: 'z' }]);
  });

  describe('FavoritesStore', () => {
    beforeEach(() => {
      localStorage.clear();
      TestBed.configureTestingModule({});
    });

    it('persiste em arauto.favoriteRepos e relê a mesma lista', () => {
      TestBed.inject(FavoritesStore).toggle(a);
      expect(JSON.parse(localStorage.getItem(KEY) ?? 'null')).toEqual([a]);
      TestBed.resetTestingModule();
      TestBed.configureTestingModule({});
      expect(TestBed.inject(FavoritesStore).favorites()).toEqual([a]);
    });

    it('desmarcar devolve o repositório para Recentes', () => {
      const store = TestBed.inject(FavoritesStore);
      store.toggle(a);
      store.toggle(a);
      expect(
        TestBed.inject(RepoStore)
          .recent()
          .map((r) => r.path),
      ).toEqual([a.path]);
    });

    it('alterna em memória mesmo se o localStorage lançar erro', () => {
      const store = TestBed.inject(FavoritesStore);
      const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
        throw new Error('quota');
      });
      try {
        store.toggle(a);
        expect(store.favorites()).toEqual([a]);
      } finally {
        spy.mockRestore();
      }
    });
  });
});
