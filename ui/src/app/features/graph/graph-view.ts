import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  afterNextRender,
  afterRenderEffect,
  computed,
  effect,
  inject,
  input,
  resource,
  signal,
  viewChild,
} from '@angular/core';

import { openUrl } from '@tauri-apps/plugin-opener';

import { badgeOf } from '../../core/forge/pr-heads';
import { PrHeadsStore } from '../../core/forge/pr-heads.store';
import { AvatarCache, initials } from '../../core/graph/avatars';
import { decodeWindow, type GraphRow } from '../../core/graph/graph-wire';
import type { PrHead } from '../../core/ipc/bindings/PrHead';
import type { RepoSummary } from '../../core/ipc/bindings/RepoSummary';
import { IpcService } from '../../core/ipc/ipc.service';
import { BranchDrag } from '../../core/repo/branch-drag';
import { SettingsStore } from '../../core/settings/settings.store';
import { RepoStore } from '../../core/repo/repo.store';
import { drawGraph, GRAPH_METRICS, type WipMarker } from './graph-painter';

/** Linhas pedidas ao núcleo por vez. */
const PAGE = 200;
/** Linhas extras acima e abaixo da área visível. */
const OVERSCAN = 10;

const relative = new Intl.RelativeTimeFormat('pt-BR', { numeric: 'auto' });
const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ['year', 365 * 86400],
  ['month', 30 * 86400],
  ['week', 7 * 86400],
  ['day', 86400],
  ['hour', 3600],
  ['minute', 60],
];

/**
 * Grafo de commits com rolagem virtual: o canvas desenha só as linhas
 * visíveis e o texto existe no DOM só para elas. As linhas chegam do núcleo em
 * páginas de {@link PAGE}, pedidas conforme a rolagem.
 */
@Component({
  selector: 'app-graph-view',
  templateUrl: './graph-view.html',
  styleUrl: './graph-view.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GraphView {
  private readonly ipc = inject(IpcService);
  private readonly destroyRef = inject(DestroyRef);
  protected readonly store = inject(RepoStore);
  protected readonly drag = inject(BranchDrag);
  protected readonly avatars = inject(AvatarCache);
  private readonly settings = inject(SettingsStore);
  private readonly prHeads = inject(PrHeadsStore);

  readonly repo = input.required<RepoSummary>();

  protected readonly rowHeight = GRAPH_METRICS.rowHeight;
  protected readonly badgeOf = badgeOf;
  /** SHA copiado há pouco (mostra o ✓). */
  protected readonly copied = signal<string | undefined>(undefined);
  private readonly scroller = viewChild.required<ElementRef<HTMLElement>>('scroller');
  private readonly canvas = viewChild.required<ElementRef<HTMLCanvasElement>>('canvas');

  private readonly scrollTop = signal(0);
  protected readonly viewportHeight = signal(0);
  private readonly pages = signal<ReadonlyMap<number, GraphRow[]>>(new Map());
  private readonly loading = new Set<number>();
  /** Páginas já recarregadas desde o último grafo novo; as outras ficam na tela até chegar a versão nova. */
  private fresh = new Set<number>();
  private resetScroll = false;

  protected readonly graphWidth = computed(() =>
    Math.max(
      GRAPH_METRICS.minColumnWidth,
      Math.min(GRAPH_METRICS.maxColumnWidth, GRAPH_METRICS.laneX(this.repo().max_width) + 4),
    ),
  );
  /** Alterações locais: a linha WIP ocupa o topo e o grafo desce uma linha. */
  protected readonly changes = computed(() => this.store.status()?.working.files ?? []);
  protected readonly offset = computed(() => (this.changes().length ? 1 : 0));
  protected readonly stagedCount = computed(() => this.changes().filter((f) => f.staged).length);
  protected readonly totalHeight = computed(
    () => (this.repo().total_commits + this.offset()) * this.rowHeight,
  );

  /** Primeira e última linha (exclusiva) a desenhar. */
  private readonly range = computed(() => {
    const total = this.repo().total_commits;
    const firstVisible = Math.floor(this.scrollTop() / this.rowHeight) - this.offset();
    const first = Math.max(0, firstVisible - OVERSCAN);
    const visible = Math.ceil(this.viewportHeight() / this.rowHeight) + 2 * OVERSCAN;
    return { first, last: Math.min(total, first + visible) };
  });

  /** Posição do HEAD no grafo, para ligar a linha WIP a ele. */
  private readonly headIndex = resource({
    params: () => {
      this.store.graphVersion();
      const repo = this.repo();
      return repo.head && this.offset() ? { repo: repo.id, id: repo.head } : undefined;
    },
    loader: ({ params }) => this.ipc.call('graph_index_of', params),
  });

  private readonly wip = computed<WipMarker | undefined>(() => {
    if (!this.offset()) return undefined;
    const index = this.headIndex.value() ?? undefined;
    const row =
      index === undefined ? undefined : this.pages().get(Math.floor(index / PAGE))?.[index % PAGE];
    return { lane: row?.lane ?? 0, color: row?.color ?? 0, headIndex: index };
  });

  /** Linhas visíveis já carregadas, com o índice absoluto. */
  protected readonly visibleRows = computed(() => {
    const { first, last } = this.range();
    const pages = this.pages();
    const out: { index: number; row: GraphRow }[] = [];
    for (let i = first; i < last; i++) {
      const row = pages.get(Math.floor(i / PAGE))?.[i % PAGE];
      if (row) out.push({ index: i, row });
    }
    return out;
  });

  constructor() {
    // O selo de PR e CI só é carregado enquanto o grafo está na tela.
    this.destroyRef.onDestroy(this.prHeads.attach());
    // Repositório trocado: volta ao topo. Mesmo repositório com grafo novo
    // (commit, fetch…): só descarta as páginas e mantém a posição.
    let lastRepoId: number | undefined;
    effect(() => {
      const id = this.repo().id;
      this.store.graphVersion();
      this.fresh = new Set();
      this.loading.clear();
      if (id !== lastRepoId) {
        lastRepoId = id;
        this.pages.set(new Map());
        this.scrollTop.set(0);
        this.resetScroll = true;
      }
    });
    afterRenderEffect(() => {
      this.repo();
      if (this.resetScroll) {
        this.resetScroll = false;
        this.scroller().nativeElement.scrollTop = 0;
      }
    });
    // Rola até a linha pedida (busca, clique numa branch), deixando-a no terço de cima.
    afterRenderEffect(() => {
      const target = this.store.jumpTo();
      if (!target) return;
      const el = this.scroller().nativeElement;
      el.scrollTop = Math.max(
        0,
        (target.index + this.offset()) * this.rowHeight - el.clientHeight / 3,
      );
      this.scrollTop.set(el.scrollTop);
    });

    // Pede as páginas que cobrem a área visível.
    effect(() => {
      const { first, last } = this.range();
      if (last === 0) return;
      for (let p = Math.floor(first / PAGE); p <= Math.floor((last - 1) / PAGE); p++) {
        void this.loadPage(p);
      }
    });

    // Redesenha quando muda o que está visível.
    afterRenderEffect(() => {
      const rows = this.visibleRows();
      const canvas = this.canvas().nativeElement;
      const width = this.graphWidth();
      const height = this.viewportHeight();
      const dpr = window.devicePixelRatio || 1;
      if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
        canvas.width = Math.round(width * dpr);
        canvas.height = Math.round(height * dpr);
      }
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      // Tema importado: as cores mudam com os tokens dele, não só com a base.
      const active = this.settings.activeFile();
      const key = `${this.settings.appliedTheme()}|${JSON.stringify(active?.tokens ?? {})}`;
      const colors = themeColors(canvas, key);
      drawGraph(ctx, rows, {
        width,
        height,
        scrollTop: this.scrollTop(),
        offset: this.offset(),
        head: this.repo().head,
        selected: this.store.selectedCommit(),
        wip: this.wip(),
        palette: colors.palette,
        background: colors.surface,
      });
    });

    afterNextRender(() => {
      const el = this.scroller().nativeElement;
      // Limitado à janela: se o layout esticar a área por engano, o canvas não
      // passa do tamanho máximo do WebKit (e some) nem cria milhares de linhas.
      const measure = () => this.viewportHeight.set(Math.min(el.clientHeight, window.innerHeight));
      const observer = new ResizeObserver(measure);
      observer.observe(el);
      measure();
      this.destroyRef.onDestroy(() => observer.disconnect());
    });
  }

  protected onScroll(event: Event): void {
    this.scrollTop.set((event.target as HTMLElement).scrollTop);
  }

  protected select(id: string): void {
    this.store.selectedCommit.set(id);
  }

  /** Linha WIP: mostra as alterações locais no painel direito. */
  protected selectWip(): void {
    this.store.selectedCommit.set(undefined);
  }

  /** Cor da lane do commit, como variável CSS. */
  protected laneColor(row: GraphRow): string {
    return `var(--lane-${row.color % 8})`;
  }

  /** Etiquetas da linha, sem HEAD: branch atual, locais, remotas, tags. */
  protected refsOf(row: GraphRow): string[] {
    const current = this.store.currentBranch();
    const rank = (r: string) =>
      r === current ? 0 : this.drag.isLocal(r) ? 1 : this.drag.isBranch(r) ? 2 : 3;
    return row.refs.filter((r) => r !== 'HEAD').sort((a, b) => rank(a) - rank(b));
  }

  /** Estilo da etiqueta: branch atual, local, remota ou tag. */
  protected refKind(ref: string): 'current' | 'local' | 'remote' | 'tag' {
    if (ref === this.store.currentBranch()) return 'current';
    if (this.drag.isLocal(ref)) return 'local';
    return this.drag.isBranch(ref) ? 'remote' : 'tag';
  }

  /** PRs abertos cujo commit de topo é este (os selos ao lado das etiquetas). */
  protected headsOf(id: string): readonly PrHead[] {
    return this.prHeads.bySha().get(id) ?? [];
  }

  protected openPr(event: Event, pr: PrHead): void {
    event.stopPropagation();
    if (pr.url.startsWith('https://')) void openUrl(pr.url);
  }

  protected switchTo(event: Event, ref: string): void {
    event.stopPropagation();
    if (this.drag.isBranch(ref)) void this.store.switchBranch(ref);
  }

  protected relativeDate(seconds: number): string {
    const diff = seconds - Date.now() / 1000;
    for (const [unit, size] of UNITS) {
      if (Math.abs(diff) >= size) return relative.format(Math.round(diff / size), unit);
    }
    return 'agora';
  }

  protected fullDate(seconds: number): string {
    return new Date(seconds * 1000).toLocaleString();
  }

  protected initialsOf(name: string): string {
    return initials(name);
  }

  protected async copySha(event: Event, id: string): Promise<void> {
    event.stopPropagation();
    await navigator.clipboard.writeText(id);
    this.copied.set(id);
    setTimeout(() => {
      if (this.copied() === id) this.copied.set(undefined);
    }, 1500);
  }

  private async loadPage(page: number): Promise<void> {
    if (this.fresh.has(page) || this.loading.has(page)) return;
    const repo = this.repo();
    const fresh = this.fresh;
    this.loading.add(page);
    try {
      const buffer = await this.ipc.call('graph_window', {
        repo: repo.id,
        start: page * PAGE,
        count: PAGE,
      });
      // Trocou de repositório ou chegou um grafo mais novo no meio do caminho.
      if (this.repo() !== repo || this.fresh !== fresh) return;
      const window = decodeWindow(buffer);
      fresh.add(page);
      this.pages.update((m) => new Map(m).set(page, window.rows));
    } finally {
      this.loading.delete(page);
    }
  }
}

/** Cores do canvas lidas dos tokens CSS, guardadas por tema (base + tokens importados). */
const colorCache = new Map<string, { surface: string; palette: string[] }>();

function themeColors(el: Element, key: string): { surface: string; palette: string[] } {
  let colors = colorCache.get(key);
  if (!colors) {
    const style = getComputedStyle(el);
    colors = {
      surface: style.getPropertyValue('--surface').trim() || '#0e1218',
      palette: Array.from(
        { length: 8 },
        (_, i) => style.getPropertyValue(`--lane-${i}`).trim() || '#888',
      ),
    };
    colorCache.set(key, colors);
  }
  return colors;
}
