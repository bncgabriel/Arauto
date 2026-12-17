import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  input,
  resource,
  signal,
} from '@angular/core';

import { IpcError, IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import {
  type BlobRef,
  type ImageSides,
  exceedsImageLimit,
  formatBytes,
  resolveImageMime,
  sizeChange,
} from './image-type';

/** Um lado já carregado: imagem pronta, lado inexistente ou aviso. */
export interface LoadedSide {
  url?: string;
  size?: number;
  warning?: string;
}

type Mode = 'side' | 'overlay';

/**
 * Antes e depois de uma imagem: lado a lado ou sobreposto com deslizante. As
 * imagens vão sempre por `<img>` com `blob:` URL, então um SVG não executa script.
 */
@Component({
  selector: 'app-image-diff',
  templateUrl: './image-diff.html',
  styleUrl: './image-diff.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ImageDiff {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);

  readonly path = input.required<string>();
  readonly sides = input.required<ImageSides>();

  protected readonly mode = signal<Mode>('side');
  protected readonly split = signal(50);
  private readonly dims = signal<{ before?: string; after?: string }>({});
  private urls: string[] = [];

  constructor() {
    inject(DestroyRef).onDestroy(() => this.revoke());
  }

  private readonly loaded = resource({
    params: () => {
      const repo = this.store.repo()?.id;
      return repo === undefined ? undefined : { repo, sides: this.sides(), path: this.path() };
    },
    loader: async ({ params }) => {
      this.revoke();
      this.dims.set({});
      const [before, after] = await Promise.all([
        this.load(params.repo, params.sides.before, params.path),
        this.load(params.repo, params.sides.after, params.path),
      ]);
      return { before, after };
    },
  });

  protected readonly before = computed(() => this.loaded.value()?.before);
  protected readonly after = computed(() => this.loaded.value()?.after);
  protected readonly isLoading = computed(() => this.loaded.isLoading());

  /** Só o depois ("Novo"), só o antes ("Removido") ou os dois. */
  protected readonly status = computed(() => {
    const [b, a] = [this.before(), this.after()];
    if (!b || !a) return undefined;
    const has = (s: LoadedSide) => !!s.url || !!s.warning;
    if (has(a) && !has(b)) return 'Novo';
    if (has(b) && !has(a)) return 'Removido';
    return has(a) ? 'Alterado' : undefined;
  });
  protected readonly both = computed(() => this.status() === 'Alterado');

  protected readonly sizes = computed(() => {
    const [b, a] = [this.before()?.size, this.after()?.size];
    return {
      before: b === undefined ? '' : formatBytes(b),
      after: a === undefined ? '' : formatBytes(a),
      change: sizeChange(b, a),
    };
  });
  protected readonly dimensions = computed(() => this.dims());
  protected readonly clip = computed(() => `inset(0 0 0 ${this.split()}%)`);

  private async load(repo: number, ref: BlobRef | undefined, path: string): Promise<LoadedSide> {
    if (!ref) return {};
    try {
      const buffer = await this.ipc.call('file_blob', { repo, rev: ref.rev, path: ref.path });
      if (buffer.byteLength === 0) return {};
      if (exceedsImageLimit(buffer.byteLength)) {
        return { warning: 'Arquivo maior que 20 MB: não é exibido como imagem.' };
      }
      const bytes = new Uint8Array(buffer);
      const type = resolveImageMime(ref.path || path, bytes);
      if (!type)
        return { size: bytes.length, warning: 'Não foi possível ler este lado como imagem.' };
      const url = URL.createObjectURL(new Blob([buffer], { type }));
      this.urls.push(url);
      return { url, size: bytes.length };
    } catch (e) {
      return {
        warning: e instanceof IpcError ? e.message : 'Não foi possível carregar este lado.',
      };
    }
  }

  private revoke(): void {
    this.urls.forEach((u) => URL.revokeObjectURL(u));
    this.urls = [];
  }

  protected onLoad(side: 'before' | 'after', event: Event): void {
    const img = event.target as HTMLImageElement;
    const text = img.naturalWidth ? `${img.naturalWidth} × ${img.naturalHeight} px` : '';
    this.dims.update((d) => ({ ...d, [side]: text }));
  }

  protected onSlide(event: Event): void {
    this.split.set(Number((event.target as HTMLInputElement).value));
  }
}
