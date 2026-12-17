import { ChangeDetectionStrategy, Component, inject } from '@angular/core';

import { FavoritesStore } from '../../core/repo/favorites';
import { RepoStore } from '../../core/repo/repo.store';
import { laneFor, shortPath } from '../../core/ui/format';

/** Favoritos da tela inicial, numa seção própria acima dos recentes. Some sem favoritos. */
@Component({
  selector: 'app-favorites',
  templateUrl: './favorites-section.html',
  styleUrl: './favorites-section.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class FavoritesSection {
  protected readonly favorites = inject(FavoritesStore);
  protected readonly store = inject(RepoStore);

  protected readonly lane = laneFor;
  protected readonly short = shortPath;

  constructor() {
    // A seção é recriada a cada vez que a home aparece: confere de novo se algum favorito sumiu.
    void this.favorites.refreshMissing();
  }

  /** Tira da lista de favoritos e da de recentes (repositório que não existe mais). */
  protected remove(path: string): void {
    this.favorites.remove(path);
    this.store.forget(path);
  }
}
