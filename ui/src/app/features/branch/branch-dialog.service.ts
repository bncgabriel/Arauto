import { Injectable, signal } from '@angular/core';

/** Pedido de nova branch: de onde partir e como mostrar a origem. */
export interface BranchRequest {
  /** Commit ou ref de partida. */
  start: string;
  /** Texto da origem (ex.: "HEAD (main)" ou "a81c92f"). */
  startLabel: string;
  /** Tipo do padrão já escolhido (feature, fix…). */
  type?: string;
}

/** Abre o diálogo de nova branch a partir de qualquer lugar. */
@Injectable({ providedIn: 'root' })
export class BranchDialogService {
  readonly request = signal<BranchRequest | undefined>(undefined);

  open(req: BranchRequest): void {
    this.request.set(req);
  }

  close(): void {
    this.request.set(undefined);
  }
}
