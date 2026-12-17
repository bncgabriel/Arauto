import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  output,
  resource,
  signal,
  viewChild,
} from '@angular/core';

import { IpcService } from '../../core/ipc/ipc.service';
import { FavoritesStore, paletteRepos } from '../../core/repo/favorites';
import { RepoStore } from '../../core/repo/repo.store';
import { laneFor, shortPath } from '../../core/ui/format';
import { match, type MatchPart } from './palette-match';

/** Comando da palette (os mesmos dos menus). */
export interface PaletteCommand {
  label: string;
  shortcut?: string;
  disabled?: boolean;
  run: () => unknown;
}

interface Item {
  group: string;
  key: string;
  parts: MatchPart[];
  meta?: string;
  hint?: string;
  dot?: string;
  mono?: boolean;
  score: number;
  run: () => unknown;
}

const LIMIT = 6;

/** Busca única: abas, repositórios recentes, branches, commits e comandos. */
@Component({
  selector: 'app-palette',
  templateUrl: './palette.html',
  styleUrl: './palette.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Palette {
  private readonly ipc = inject(IpcService);
  private readonly store = inject(RepoStore);
  private readonly favorites = inject(FavoritesStore);

  readonly commands = input<PaletteCommand[]>([]);
  /** Texto inicial (ex.: ">" para abrir já filtrando comandos). */
  readonly initial = input('');
  readonly closed = output();

  private readonly box = viewChild.required<ElementRef<HTMLInputElement>>('box');
  protected readonly query = signal('');
  protected readonly active = signal(0);

  private readonly mode = computed(() => {
    const q = this.query();
    if (q.startsWith('>')) return { only: 'cmd', text: q.slice(1) };
    if (q.startsWith('@')) return { only: 'branch', text: q.slice(1) };
    return { only: '', text: q };
  });

  /** Commits do repositório aberto que casam com a busca (pela busca do núcleo). */
  private readonly commits = resource({
    params: () => {
      const repo = this.store.repo();
      const { only, text } = this.mode();
      return repo && !only && text.trim().length >= 3
        ? { repo: repo.id, query: text.trim() }
        : undefined;
    },
    loader: async ({ params, abortSignal }) => {
      await new Promise((r) => setTimeout(r, 150));
      if (abortSignal.aborted) return [];
      return this.ipc.call('graph_search', params);
    },
  });

  protected readonly items = computed<Item[]>(() => {
    const { only, text } = this.mode();
    const out: Item[] = [];
    const add = (
      group: string,
      list: Omit<Item, 'group' | 'parts' | 'score'>[],
      label: (i: number) => string,
    ) => {
      const found: Item[] = [];
      list.forEach((it, i) => {
        const m = match(label(i), text);
        if (m) found.push({ ...it, group, parts: m.parts, score: m.score });
      });
      found.sort((a, b) => a.score - b.score);
      out.push(...found.slice(0, LIMIT));
    };

    if (!only) {
      const { favorites, tabs, recent } = paletteRepos(
        this.store.tabs(),
        this.store.recent(),
        this.favorites.favorites(),
      );
      add(
        'Favoritos',
        favorites.map((f) => ({
          key: 'fav:' + f.path,
          meta: shortPath(f.path),
          hint: 'Abrir',
          dot: laneFor(f.name),
          run: () => this.store.open(f.path),
        })),
        (i) => favorites[i].name,
      );
      add(
        'Abas abertas',
        tabs.map((t, i) => ({
          key: 'tab:' + t.path,
          meta: [t.branch, t.behind ? `${t.behind} commits para baixar` : '']
            .filter(Boolean)
            .join(' · '),
          hint: i < 9 ? `Ctrl ${i + 1}` : undefined,
          dot: laneFor(t.name),
          run: () => this.store.open(t.path),
        })),
        (i) => tabs[i].name,
      );
      add(
        'Recentes',
        recent.map((r) => ({
          key: 'recent:' + r.path,
          meta: shortPath(r.path),
          hint: 'Abrir',
          dot: laneFor(r.name),
          run: () => this.store.open(r.path),
        })),
        (i) => recent[i].name,
      );
    }
    if (!only || only === 'branch') {
      const refs = (this.store.status()?.refs ?? []).filter(
        (r) => r.kind === 'local' || r.kind === 'remote',
      );
      add(
        'Branches',
        refs.map((r) => ({
          key: 'ref:' + r.full_name,
          meta: r.is_head ? 'atual' : r.kind === 'remote' ? 'remota' : undefined,
          hint: r.is_head ? undefined : 'Trocar',
          mono: true,
          run: () => this.store.switchBranch(r.name),
        })),
        (i) => refs[i].name,
      );
    }
    if (!only) {
      for (const h of (this.commits.value() ?? []).slice(0, LIMIT)) {
        out.push({
          group: 'Commits',
          key: 'commit:' + h.id,
          parts: [{ text: h.summary, hit: false }],
          meta: `${h.id.slice(0, 7)} · ${h.author_name}`,
          hint: 'Mostrar',
          score: 0,
          run: () => {
            this.store.jumpTo.set({ index: h.index });
            this.store.selectedCommit.set(h.id);
          },
        });
      }
    }
    if (!only || only === 'cmd') {
      const cmds = this.commands().filter((c) => !c.disabled);
      add(
        'Comandos',
        cmds.map((c) => ({ key: 'cmd:' + c.label, hint: c.shortcut, run: c.run })),
        (i) => cmds[i].label,
      );
    }
    return out;
  });

  constructor() {
    afterNextRender(() => {
      this.query.set(this.initial());
      const el = this.box().nativeElement;
      el.value = this.initial();
      el.focus();
    });
    // Nova busca: volta ao primeiro resultado.
    effect(() => {
      this.query();
      this.active.set(0);
    });
  }

  protected isFirstOfGroup(index: number): boolean {
    const list = this.items();
    return index === 0 || list[index - 1].group !== list[index].group;
  }

  protected keydown(event: KeyboardEvent): void {
    const n = this.items().length;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (n) this.active.update((i) => (i + 1) % n);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (n) this.active.update((i) => (i - 1 + n) % n);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      this.choose(this.active());
    } else if (event.key === 'Escape') {
      event.preventDefault();
      this.closed.emit();
    }
  }

  protected choose(index: number): void {
    const item = this.items()[index];
    if (!item) return;
    this.closed.emit();
    void item.run();
  }
}
