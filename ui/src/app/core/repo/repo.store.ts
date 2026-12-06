import { DestroyRef, Injectable, computed, inject, signal } from '@angular/core';

import type { ErrorCode } from '../ipc/bindings/ErrorCode';
import type { ForgeAccount } from '../ipc/bindings/ForgeAccount';
import type { ForgeRepo } from '../ipc/bindings/ForgeRepo';
import type { RepoStatus } from '../ipc/bindings/RepoStatus';
import type { RepoSummary } from '../ipc/bindings/RepoSummary';
import { IpcError, IpcService } from '../ipc/ipc.service';

const RECENT_KEY = 'arauto.recentRepos';
const MAX_RECENT = 10;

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
  provider?: string;
}

/**
 * Estado do repositório aberto: resumo do grafo, status, seleção e ações.
 * Toda ação passa por {@link run}, que guarda o erro para a barra de status.
 */
@Injectable({ providedIn: 'root' })
export class RepoStore {
  private readonly ipc = inject(IpcService);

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

  readonly busy = signal(false);
  readonly error = signal<string | undefined>(undefined);
  /** Categoria do último erro (ex.: `auth` oferece conectar a conta). */
  readonly errorCode = signal<ErrorCode | undefined>(undefined);
  /** Repositório no GitHub ligado a um remoto, se houver. */
  readonly forge = signal<ForgeRepo | undefined>(undefined);
  /** Conta conectada ao host de {@link forge}. */
  readonly account = signal<ForgeAccount | undefined>(undefined);
  readonly recent = signal<string[]>(loadRecent());

  readonly currentBranch = computed(() => this.status()?.working.branch);
  readonly detached = computed(() => {
    const st = this.status();
    return !!st && !st.working.branch && !!st.working.head;
  });
  readonly changeCount = computed(() => this.status()?.working.files.length ?? 0);

  constructor() {
    if (!this.ipc.available) return;
    const unlisten = this.ipc.on('repo://changed', (ev) => {
      if (ev.repo !== this.repo()?.id) return;
      void this.reloadStatus();
      if (ev.refs) void this.reloadGraph();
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
    await this.adopt(() => this.ipc.call('repo_init', { path }));
  }

  async clone(url: string, dest: string): Promise<void> {
    await this.adopt(() => this.ipc.call('repo_clone', { url, dest }));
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

  async reloadStatus(): Promise<void> {
    const r = this.repo();
    if (!r) return;
    try {
      const next = await this.ipc.call('repo_status', { repo: r.id });
      // Status igual ao atual não redesenha nada (o watcher avisa com folga).
      if (JSON.stringify(next) !== JSON.stringify(this.status())) this.status.set(next);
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
    this.repo.set(opened);
    this.selectedCommit.set(undefined);
    this.selectedChange.set(undefined);
    this.selectedCommitFile.set(undefined);
    this.remember(opened.path);
    if (!this.tabs().some((t) => t.path === opened.path)) {
      this.tabs.update((t) => [...t, { path: opened.path, name: opened.name }]);
    }
    await Promise.all([this.reloadStatus(), this.loadForge(opened.id)]);
    const provider = this.forge() ? 'GitHub' : undefined;
    this.tabs.update((t) => t.map((x) => (x.path === opened.path ? { ...x, provider } : x)));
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

  private remember(path: string): void {
    const list = [path, ...this.recent().filter((p) => p !== path)].slice(0, MAX_RECENT);
    this.recent.set(list);
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  }

  forget(path: string): void {
    const list = this.recent().filter((p) => p !== path);
    this.recent.set(list);
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  }
}

function loadRecent(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((p): p is string => typeof p === 'string') : [];
  } catch {
    return [];
  }
}
