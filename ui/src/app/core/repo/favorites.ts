import { Injectable, inject, signal } from '@angular/core';

import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from './repo.store';

const KEY = 'arauto.favoriteRepos';

/** Repositório marcado como favorito. A identidade é o caminho. */
export interface FavoriteRepo {
  path: string;
  name: string;
}

/** Lê a lista guardada. Qualquer coisa inesperada vira lista vazia. */
export function readFavorites(raw: string | null): FavoriteRepo[] {
  let value: unknown;
  try {
    value = JSON.parse(raw ?? 'null');
  } catch {
    return [];
  }
  if (!Array.isArray(value)) return [];
  const seen = new Set<string>();
  const out: FavoriteRepo[] = [];
  for (const item of value as unknown[]) {
    if (!item || typeof item !== 'object') continue;
    const { path, name } = item as Partial<Record<keyof FavoriteRepo, unknown>>;
    if (typeof path !== 'string' || typeof name !== 'string' || seen.has(path)) continue;
    seen.add(path);
    out.push({ path, name });
  }
  return out;
}

export function isFavorite(list: FavoriteRepo[], path: string): boolean {
  return list.some((f) => f.path === path);
}

/** Tira o favorito se já está; senão acrescenta no fim. Não muta a entrada. */
export function toggleFavorite(list: FavoriteRepo[], repo: FavoriteRepo): FavoriteRepo[] {
  if (isFavorite(list, repo.path)) return list.filter((f) => f.path !== repo.path);
  return [...list, { path: repo.path, name: repo.name }];
}

/** Itens (de recentes, por exemplo) sem os que são favoritos. */
export function withoutFavorites<T extends { path: string }>(
  items: T[],
  favorites: FavoriteRepo[],
): T[] {
  return items.filter((i) => !isFavorite(favorites, i.path));
}

/**
 * Listas da palette, na ordem final: favoritos primeiro; abas como vieram;
 * recentes sem os favoritos e sem as abas já abertas.
 */
export function paletteRepos<T extends { path: string }, R extends { path: string }>(
  tabs: T[],
  recent: R[],
  favorites: FavoriteRepo[],
): { favorites: FavoriteRepo[]; tabs: T[]; recent: R[] } {
  const open = new Set(tabs.map((t) => t.path));
  return {
    favorites,
    tabs,
    recent: recent.filter((r) => !open.has(r.path) && !isFavorite(favorites, r.path)),
  };
}

/** Favoritos guardados no localStorage, com os que sumiram do disco marcados. */
@Injectable({ providedIn: 'root' })
export class FavoritesStore {
  private readonly ipc = inject(IpcService);
  private readonly repos = inject(RepoStore);

  readonly favorites = signal<FavoriteRepo[]>(readStored());
  /** Caminhos dos favoritos que não existem mais no disco. */
  readonly missing = signal<ReadonlySet<string>>(new Set());

  constructor() {
    void this.refreshMissing();
  }

  /** Marca ou desmarca. Ao desmarcar, o repositório volta a Recentes. */
  toggle(repo: FavoriteRepo): void {
    const list = toggleFavorite(this.favorites(), repo);
    this.set(list);
    if (!isFavorite(list, repo.path)) this.repos.rememberRecent(repo.path, repo.name);
  }

  remove(path: string): void {
    this.set(this.favorites().filter((f) => f.path !== path));
  }

  /** Pergunta ao núcleo quais caminhos favoritos não são mais pastas. */
  async refreshMissing(): Promise<void> {
    if (!this.ipc.available) return;
    const paths = this.favorites().map((f) => f.path);
    if (!paths.length) {
      this.missing.set(new Set());
      return;
    }
    try {
      this.missing.set(new Set(await this.ipc.call('paths_missing', { paths })));
    } catch {
      this.missing.set(new Set());
    }
  }

  private set(list: FavoriteRepo[]): void {
    this.favorites.set(list);
    try {
      localStorage.setItem(KEY, JSON.stringify(list));
    } catch {
      // Sem armazenamento: a lista segue em memória.
    }
    void this.refreshMissing();
  }
}

function readStored(): FavoriteRepo[] {
  try {
    return readFavorites(localStorage.getItem(KEY));
  } catch {
    return [];
  }
}
