import { DestroyRef, Injectable, computed, effect, inject, signal, untracked } from '@angular/core';

import type { ErrorCode } from '../ipc/bindings/ErrorCode';
import type { ForgeAccount } from '../ipc/bindings/ForgeAccount';
import type { ForgeRepo } from '../ipc/bindings/ForgeRepo';
import type { GraphFilter } from '../ipc/bindings/GraphFilter';
import type { RepoStatus } from '../ipc/bindings/RepoStatus';
import type { RepoSummary } from '../ipc/bindings/RepoSummary';
import type { UndoState } from '../ipc/bindings/UndoState';
import { IpcError, IpcService } from '../ipc/ipc.service';
import { SettingsStore } from '../settings/settings.store';
import { type ProviderKind, asProviderKind, githubKind } from '../ui/provider';
import {
  emptyGraphFilter,
  isFilterActive,
  isolateOnly,
  loadGraphFilter,
  pruneFilter,
  saveGraphFilter,
  toggleVisible,
} from './graph-filter';

const RECENT_KEY = 'arauto.recentRepos';
const SESSION_KEY = 'arauto.session';
const MAX_RECENT = 10;

/** Repositório aberto recentemente. */
export interface RecentRepo {
  path: string;
  name: string;
  /** Quando foi aberto pela última vez (ms desde 1970). */
  openedAt: number;
  provider?: ProviderKind;
}

export type RepoView =
  | 'history'
  | 'issues'
  | 'new-issue'
  | 'pulls'
  | 'new-pull'
  | 'pipelines'
  | 'work'
  | 'conflicts'
  | 'rebase'
  | 'purge';

/** Arquivo selecionado no painel de alterações. */
export interface SelectedChange {
  path: string;
  staged: boolean;
  untracked: boolean;
}

/** Aba de repositório aberta nesta sessão. */
export interface RepoTab {
  path: string;
  name: string;
  /** Provedor detectado pelos remotos (ex.: GitHub), se já conhecido. */
  provider?: ProviderKind;
  /** Última situação vista: branch, arquivos alterados e commits para baixar. */
  branch?: string;
  changes?: number;
  behind?: number;
}

/**
 * Estado do repositório aberto: resumo do grafo, status, seleção e ações.
 * Toda ação passa por {@link run}, que guarda o erro para a barra de status.
 */
@Injectable({ providedIn: 'root' })
export class RepoStore {
  private readonly ipc = inject(IpcService);
  private readonly appSettings = inject(SettingsStore);

  readonly repo = signal<RepoSummary | undefined>(undefined);
  readonly status = signal<RepoStatus | undefined>(undefined);
  readonly selectedCommit = signal<string | undefined>(undefined);
  readonly selectedChange = signal<SelectedChange | undefined>(undefined);
  /** Arquivo do commit selecionado cujo diff aparece embaixo do grafo. */
  readonly selectedCommitFile = signal<string | undefined>(undefined);
  /** Abas desta sessão; só uma fica aberta no núcleo por vez. */
  readonly tabs = signal<RepoTab[]>([]);
  /** Linha do grafo para onde rolar (busca, clique numa branch). */
  readonly jumpTo = signal<{ index: number } | undefined>(undefined);
  /** Incrementado quando o grafo precisa ser recarregado sem trocar de repositório. */
  readonly graphVersion = signal(0);
  readonly graphFilter = signal<GraphFilter>(emptyGraphFilter());

  readonly busy = signal(false);
  readonly error = signal<string | undefined>(undefined);
  /** Categoria do último erro (ex.: `auth` oferece conectar a conta). */
  readonly errorCode = signal<ErrorCode | undefined>(undefined);
  /** Repositório no GitHub ligado a um remoto, se houver. */
  readonly forge = signal<ForgeRepo | undefined>(undefined);
  /** Conta conectada ao host de {@link forge}. */
  readonly account = signal<ForgeAccount | undefined>(undefined);
  readonly recent = signal<RecentRepo[]>(loadRecent());
  /** Tela da área de trabalho: histórico (grafo), issues ou pull requests. */
  readonly view = signal<RepoView>('history');
  /** Arquivo aberto na tela de conflitos. */
  readonly conflictPath = signal<string | undefined>(undefined);

  /** Base do rebase interativo aberto. */
  readonly rebaseOnto = signal<string | undefined>(undefined);

  /** Abre o rebase interativo da branch atual sobre `onto`. */
  startRebase(onto?: string): void {
    this.rebaseOnto.set(onto);
    this.view.set('rebase');
  }

  /** Caminho já preenchido no assistente de remoção do histórico. */
  readonly purgePath = signal<string | undefined>(undefined);

  /** Abre o assistente que remove um arquivo de todo o histórico. */
  startPurge(path?: string): void {
    this.purgePath.set(path);
    this.view.set('purge');
  }

  /** Abre a tela de conflitos (no arquivo pedido, se houver). */
  resolveConflicts(path?: string): void {
    this.conflictPath.set(path);
    this.view.set('conflicts');
  }

  readonly currentBranch = computed(() => this.status()?.working.branch);
  readonly detached = computed(() => {
    const st = this.status();
    return !!st && !st.working.branch && !!st.working.head;
  });
  readonly changeCount = computed(() => this.status()?.working.files.length ?? 0);

  constructor() {
    // Guarda nas abas a situação de cada repositório, para quando não estiver aberto.
    effect(() => {
      const r = this.repo();
      const w = this.status()?.working;
      if (!r || !w) return;
      untracked(() =>
        this.tabs.update((list) =>
          list.map((t) =>
            t.path === r.path
              ? { ...t, branch: w.branch, changes: w.files.length, behind: w.behind }
              : t,
          ),
        ),
      );
    });
    // Abas e aba ativa da sessão, para reabrir ao iniciar.
    effect(() => {
      const tabs = this.tabs().map((t) => ({ path: t.path, name: t.name }));
      const active = this.repo()?.path;
      localStorage.setItem(SESSION_KEY, JSON.stringify({ tabs, active }));
    });
    if (!this.ipc.available) return;
    // Outro repositório na frente: o que dá para desfazer é o dele.
    const repoId = computed(() => this.repo()?.id);
    effect(() => {
      const id = repoId();
      untracked(() => void this.reloadUndo(id));
    });
    const unlisten = this.ipc.on('repo://changed', (ev) => {
      if (ev.repo !== this.repo()?.id) return;
      void this.reloadStatus();
      if (ev.refs) {
        void this.reloadGraph();
        void this.reloadUndo();
      }
    });
    inject(DestroyRef).onDestroy(() => void unlisten.then((fn) => fn()));
  }

  /** Executa uma ação, marca ocupado e guarda o erro (se houver). */
  async run<T>(action: () => Promise<T>): Promise<T | undefined> {
    this.busy.set(true);
    this.error.set(undefined);
    this.errorCode.set(undefined);
    try {
      return await action();
    } catch (e) {
      if (e instanceof IpcError) {
        const { message, action: hint, code } = e.error;
        // Cancelado pela própria pessoa: não é erro para mostrar.
        if (code === 'cancelled') return undefined;
        this.error.set(hint ? `${message}\n${hint}` : message);
        this.errorCode.set(code);
      } else {
        this.error.set(String(e));
      }
      return undefined;
    } finally {
      this.busy.set(false);
    }
  }

  async open(path: string): Promise<void> {
    await this.adopt(() => this.ipc.call('repo_open', { path }));
  }

  async init(path: string): Promise<void> {
    const branch = this.appSettings.value().defaultBranch.trim() || undefined;
    await this.adopt(() => this.ipc.call('repo_init', { path, branch }));
  }

  /** Clona e abre. Devolve se deu certo. */
  async clone(
    url: string,
    dest: string,
    opts: { submodules?: boolean; shallow?: boolean; branch?: string } = {},
  ): Promise<boolean> {
    await this.adopt(() => this.ipc.call('repo_clone', { url, dest, ...opts }));
    return !this.error();
  }

  close(): void {
    const r = this.repo();
    if (r) void this.ipc.call('repo_close', { repo: r.id });
    this.repo.set(undefined);
    this.status.set(undefined);
    this.forge.set(undefined);
    this.account.set(undefined);
    this.selectedCommit.set(undefined);
    this.selectedChange.set(undefined);
    this.selectedCommitFile.set(undefined);
  }

  /** Fecha a aba; se era a aberta, abre a vizinha ou volta à tela inicial. */
  async closeTab(path: string): Promise<void> {
    const list = this.tabs();
    const i = list.findIndex((t) => t.path === path);
    if (i < 0) return;
    const rest = list.filter((t) => t.path !== path);
    this.tabs.set(rest);
    if (this.repo()?.path !== path) return;
    const next = rest[Math.min(i, rest.length - 1)];
    if (next) await this.open(next.path);
    else this.close();
  }

  /** O que dá para desfazer e refazer no repositório aberto. */
  readonly undoState = signal<UndoState>({});

  async reloadUndo(id = this.repo()?.id): Promise<void> {
    if (id === undefined) {
      this.undoState.set({});
      return;
    }
    let state: UndoState = {};
    try {
      state = await this.ipc.call('undo_state', { repo: id });
    } catch {
      // Sem histórico: fica tudo desligado.
    }
    if (this.repo()?.id === id) this.undoState.set(state);
  }

  /** Desfaz (ou refaz) a última operação do app neste repositório. */
  async undo(redo = false): Promise<void> {
    const r = this.repo();
    if (!r || this.busy()) return;
    if (!(redo ? this.undoState().redo : this.undoState().undo)) return;
    await this.run(() => this.ipc.call(redo ? 'redo' : 'undo', { repo: r.id }));
    await this.reloadUndo();
  }

  async reloadStatus(): Promise<void> {
    const r = this.repo();
    if (!r) return;
    try {
      const next = await this.ipc.call('repo_status', { repo: r.id });
      // Status igual ao atual não redesenha nada (o watcher avisa com folga).
      if (JSON.stringify(next) !== JSON.stringify(this.status())) this.status.set(next);
      const branchNames = next.refs
        .filter((ref) => ref.kind === 'local' || ref.kind === 'remote')
        .map((ref) => ref.name);
      const pruned = pruneFilter(this.graphFilter(), branchNames);
      if (pruned !== this.graphFilter()) {
        void this.applyGraphFilter(pruned);
      }
    } catch (e) {
      this.error.set(e instanceof IpcError ? e.message : String(e));
    }
  }

  async reloadGraph(): Promise<void> {
    const r = this.repo();
    if (!r) return;
    const updated = await this.ipc.call('repo_refresh', { repo: r.id });
    if (this.repo()?.id !== r.id) return;
    this.repo.set(updated);
    this.graphVersion.update((v) => v + 1);
  }

  async toggleBranchVisible(name: string): Promise<void> {
    const res = toggleVisible(this.graphFilter(), name, this.currentBranch());
    if (res.blocked) {
      this.error.set(res.blocked);
      return;
    }
    await this.applyGraphFilter(res.filter);
  }

  async isolateBranch(name: string): Promise<void> {
    await this.applyGraphFilter(isolateOnly(this.graphFilter(), name));
  }

  async showAllBranches(): Promise<void> {
    await this.applyGraphFilter(emptyGraphFilter());
  }

  private async applyGraphFilter(filter: GraphFilter): Promise<void> {
    const r = this.repo();
    if (!r) return;
    this.graphFilter.set(filter);
    saveGraphFilter(localStorage, r.path, filter);
    const updated = await this.run(() => this.ipc.call('set_graph_filter', { repo: r.id, filter }));
    if (!updated || this.repo()?.id !== r.id) return;
    this.repo.set(updated);
    this.graphVersion.update((v) => v + 1);
  }

  /**
   * Troca para a branch (`git switch`). Remota: usa a local de mesmo nome se
   * existir; senão cria uma local que a acompanha (`git switch --track`).
   */
  async switchBranch(name: string): Promise<void> {
    const r = this.repo();
    if (!r) return;
    const refs = this.status()?.refs ?? [];
    const local = refs.find((x) => x.kind === 'local' && x.name === name);
    if (local) {
      if (!local.is_head)
        await this.run(() => this.ipc.call('checkout', { repo: r.id, branch: name }));
      return;
    }
    if (!refs.some((x) => x.kind === 'remote' && x.name === name)) return;
    const short = name.slice(name.indexOf('/') + 1);
    const existing = refs.find((x) => x.kind === 'local' && x.name === short);
    await this.run(() =>
      existing
        ? existing.is_head
          ? Promise.resolve()
          : this.ipc.call('checkout', { repo: r.id, branch: short })
        : this.ipc.call('checkout_remote', { repo: r.id, branch: name }),
    );
  }

  /** Rola o grafo até o commit, se ele estiver no histórico carregado. */
  async reveal(commit: string): Promise<void> {
    const r = this.repo();
    if (!r) return;
    const index = await this.ipc.call('graph_index_of', { repo: r.id, id: commit });
    if (index !== null) this.jumpTo.set({ index });
    this.selectedCommit.set(commit);
  }

  private async adopt(open: () => Promise<RepoSummary>): Promise<void> {
    const previous = this.repo();
    const opened = await this.run(open);
    if (!opened) return;
    if (previous) void this.ipc.call('repo_close', { repo: previous.id });
    if (previous?.path !== opened.path) this.view.set('history');
    this.repo.set(opened);
    const savedFilter = loadGraphFilter(localStorage, opened.path);
    this.graphFilter.set(savedFilter);
    this.selectedCommit.set(undefined);
    this.selectedChange.set(undefined);
    this.selectedCommitFile.set(undefined);
    this.remember(opened.path, opened.name);
    if (!this.tabs().some((t) => t.path === opened.path)) {
      this.tabs.update((t) => [...t, { path: opened.path, name: opened.name }]);
    }
    await Promise.all([this.reloadStatus(), this.loadForge(opened.id)]);
    if (isFilterActive(savedFilter) && this.repo()?.id === opened.id) {
      await this.applyGraphFilter(savedFilter);
    }
    const forge = this.forge();
    const provider = forge ? githubKind(forge.host) : undefined;
    this.tabs.update((t) => t.map((x) => (x.path === opened.path ? { ...x, provider } : x)));
    this.remember(opened.path, opened.name, provider);
  }

  /**
   * Abas da sessão anterior: volta a lista e abre a que estava ativa. As
   * outras só abrem quando clicadas.
   */
  async restoreSession(): Promise<void> {
    try {
      const raw: unknown = JSON.parse(localStorage.getItem(SESSION_KEY) ?? 'null');
      if (!raw || typeof raw !== 'object') return;
      const { tabs, active } = raw as { tabs?: unknown; active?: unknown };
      if (!Array.isArray(tabs)) return;
      const list = tabs.filter(
        (t): t is RepoTab => !!t && typeof t.path === 'string' && typeof t.name === 'string',
      );
      if (!list.length) return;
      this.tabs.set(list.map((t) => ({ path: t.path, name: t.name })));
      const first = list.find((t) => t.path === active) ?? list[0];
      await this.open(first.path);
      // Não abriu (pasta apagada, movida): tira da lista.
      if (this.repo()?.path !== first.path) {
        this.tabs.update((t) => t.filter((x) => x.path !== first.path));
      }
    } catch {
      // Sessão corrompida: começa do zero.
    }
  }

  /** Detecta o GitHub pelos remotos e lê a conta guardada (sem rede). */
  async loadForge(repo: number): Promise<void> {
    try {
      const forge = (await this.ipc.call('repo_forge', { repo })) ?? undefined;
      this.forge.set(forge);
      this.account.set(
        forge
          ? ((await this.ipc.call('forge_account', { host: forge.host })) ?? undefined)
          : undefined,
      );
    } catch {
      // Sem cofre de senhas ou sem remoto: o app funciona sem a conta.
      this.account.set(undefined);
    }
  }

  private remember(path: string, name: string, provider?: ProviderKind): void {
    const previous = this.recent().find((r) => r.path === path);
    const entry: RecentRepo = {
      path,
      name,
      openedAt: Date.now(),
      provider: provider ?? previous?.provider,
    };
    const list = [entry, ...this.recent().filter((r) => r.path !== path)].slice(0, MAX_RECENT);
    this.recent.set(list);
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  }

  forget(path: string): void {
    const list = this.recent().filter((r) => r.path !== path);
    this.recent.set(list);
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  }

  /**
   * Põe de volta em Recentes um repositório que saiu da lista (ex.: ao
   * desfavoritar). Vai para o fim, com data zerada; se a lista está cheia, sai o último.
   */
  rememberRecent(path: string, name: string): void {
    if (this.recent().some((r) => r.path === path)) return;
    const list = [...this.recent().slice(0, MAX_RECENT - 1), { path, name, openedAt: 0 }];
    this.recent.set(list);
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  }
}

function loadRecent(): RecentRepo[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    if (!Array.isArray(v)) return [];
    return v.flatMap((item: unknown): RecentRepo[] => {
      // Versões antigas guardavam só o caminho.
      if (typeof item === 'string') {
        return [{ path: item, name: item.split(/[\\/]/).pop() || item, openedAt: 0 }];
      }
      if (item && typeof item === 'object' && typeof (item as RecentRepo).path === 'string') {
        const r = item as RecentRepo;
        return [
          {
            ...r,
            name: r.name || r.path,
            openedAt: Number(r.openedAt) || 0,
            provider: asProviderKind(r.provider),
          },
        ];
      }
      return [];
    });
  } catch {
    return [];
  }
}
