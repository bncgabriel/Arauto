import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  resource,
  signal,
  untracked,
} from '@angular/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';

import type { PendingOp } from './core/ipc/bindings/PendingOp';
import type { SearchHit } from './core/ipc/bindings/SearchHit';
import { IpcService } from './core/ipc/ipc.service';
import { AvatarCache, initials } from './core/graph/avatars';
import { JobsStore } from './core/jobs/jobs.store';
import { RepoStore } from './core/repo/repo.store';
import { DialogHost } from './core/ui/dialog-host/dialog-host';
import { DialogService } from './core/ui/dialog.service';
import { ChangesPanel } from './features/changes/changes-panel';
import { CommitPanel } from './features/commit/commit-panel';
import { DiffPanel } from './features/diff/diff-panel';
import { GraphView } from './features/graph/graph-view';
import { Sidebar } from './features/sidebar/sidebar';

const DIFF_HEIGHT_KEY = 'arauto.diffHeight';

/** Item de menu da barra de título. */
interface MenuItem {
  label: string;
  shortcut?: string;
  disabled?: boolean;
  run: () => unknown;
}

const PENDING_LABEL: Record<PendingOp, string> = {
  merge: 'Merge em andamento',
  rebase: 'Rebase em andamento',
  cherry_pick: 'Cherry-pick em andamento',
  revert: 'Revert em andamento',
  bisect: 'Bisect em andamento',
};

@Component({
  selector: 'app-root',
  imports: [GraphView, Sidebar, ChangesPanel, CommitPanel, DiffPanel, DialogHost],
  templateUrl: './app.html',
  styleUrl: './app.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    '(document:keydown)': 'shortcut($event)',
    '(document:click)': 'closeMenus()',
  },
})
export class App {
  private readonly ipc = inject(IpcService);
  private readonly jobs = inject(JobsStore);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);
  protected readonly avatars = inject(AvatarCache);

  protected readonly inTauri = this.ipc.available;
  protected readonly info = resource({
    loader: () => (this.inTauri ? this.ipc.call('app_info') : Promise.resolve(undefined)),
  });

  /** Menu aberto: da barra de título ou o seletor de branch. */
  protected readonly openMenu = signal<string | undefined>(undefined);
  /** Altura do diff embaixo do grafo, em px. */
  protected readonly diffHeight = signal(Number(localStorage.getItem(DIFF_HEIGHT_KEY)) || 320);
  protected readonly query = signal('');
  protected readonly hits = signal<SearchHit[] | undefined>(undefined);

  protected readonly progress = computed(() => {
    const job = this.jobs.active()[0];
    return job ? (job.message ?? job.label) : undefined;
  });
  protected readonly pending = computed(() => {
    const op = this.store.status()?.working && this.store.status()?.pending;
    return op ? PENDING_LABEL[op] : undefined;
  });
  protected readonly working = computed(() => this.store.status()?.working);
  protected readonly queued = computed(() => this.jobs.active().length);
  protected readonly locals = computed(() =>
    (this.store.status()?.refs ?? []).filter((r) => r.kind === 'local'),
  );
  /** Há um arquivo selecionado para mostrar o diff embaixo do grafo. */
  protected readonly showDiff = computed(() =>
    this.store.selectedCommit() ? !!this.store.selectedCommitFile() : !!this.store.selectedChange(),
  );
  protected readonly accountInitials = computed(() => {
    const a = this.store.account();
    return a ? initials(a.name ?? a.login) : '';
  });

  protected readonly menus = computed<{ label: string; items: MenuItem[] }[]>(() => {
    const repo = !!this.store.repo();
    const forge = !!this.store.forge();
    return [
      {
        label: 'Arquivo',
        items: [
          { label: 'Abrir repositório…', shortcut: 'Ctrl+O', run: () => this.openRepo() },
          { label: 'Clonar…', run: () => this.cloneRepo() },
          { label: 'Novo repositório…', run: () => this.initRepo() },
          {
            label: 'Fechar repositório',
            disabled: !repo,
            run: () => this.closeCurrent(),
          },
          { label: 'Sair', shortcut: 'Ctrl+Q', run: () => this.windowAction('close') },
        ],
      },
      {
        label: 'Editar',
        items: [
          { label: 'Desfazer', shortcut: 'Ctrl+Z', disabled: true, run: () => undefined },
          { label: 'Refazer', shortcut: 'Ctrl+Shift+Z', disabled: true, run: () => undefined },
          { label: 'Buscar', shortcut: 'Ctrl+K', disabled: !repo, run: () => this.focusSearch() },
        ],
      },
      {
        label: 'Repositório',
        items: [
          { label: 'Fetch', disabled: !repo, run: () => this.fetch() },
          { label: 'Pull', disabled: !repo, run: () => this.pull() },
          { label: 'Push', disabled: !repo, run: () => this.push() },
          { label: 'Nova branch…', disabled: !repo, run: () => this.newBranch() },
          {
            label: 'Guardar alterações (stash)…',
            disabled: !this.store.changeCount(),
            run: () => this.stash(),
          },
          {
            label: 'Criar pull request no GitHub',
            disabled: !this.canOpenPr(),
            run: () => this.openPr(),
          },
          {
            label: this.store.account() ? 'Desconectar GitHub…' : 'Conectar GitHub…',
            disabled: !forge,
            run: () => (this.store.account() ? this.disconnectGitHub() : this.connectGitHub()),
          },
        ],
      },
      {
        label: 'Exibir',
        items: [
          {
            label: this.avatars.choice()
              ? 'Esconder fotos dos autores'
              : 'Mostrar fotos dos autores',
            run: () => this.avatars.choose(!this.avatars.choice()),
          },
          {
            label: 'Alterações locais',
            disabled: !repo,
            run: () => this.store.selectedCommit.set(undefined),
          },
        ],
      },
      {
        label: 'Ajuda',
        items: [
          {
            label: `Sobre o Arauto ${this.info.value()?.version ?? ''}`.trim(),
            run: () =>
              this.dialogs.confirm(
                `Arauto ${this.info.value()?.version ?? ''}`,
                `Cliente Git para desktop.\ngit ${this.info.value()?.git_version ?? 'não encontrado'}`,
                'Fechar',
              ),
          },
        ],
      },
    ];
  });

  constructor() {
    if (!this.inTauri) return;
    void this.ipc.call('startup_repo').then((path) => {
      if (path) void this.store.open(path);
    });
    // Repositório recém-aberto sem alterações locais: começa no commit do HEAD.
    let started: number | undefined;
    effect(() => {
      const repo = this.store.repo();
      const status = this.store.status();
      if (!repo || !status || started === repo.id) return;
      started = repo.id;
      untracked(() => {
        if (!status.working.files.length && !this.store.selectedCommit() && repo.head) {
          this.store.selectedCommit.set(repo.head);
        }
      });
    });
  }

  protected repoId(): number {
    const r = this.store.repo();
    if (!r) throw new Error('nenhum repositório aberto');
    return r.id;
  }

  protected async openRepo(): Promise<void> {
    const path = await openDialog({ directory: true, title: 'Abrir repositório' });
    if (typeof path === 'string') await this.store.open(path);
  }

  protected async initRepo(): Promise<void> {
    const path = await openDialog({ directory: true, title: 'Pasta do novo repositório' });
    if (typeof path === 'string') await this.store.init(path);
  }

  protected async cloneRepo(): Promise<void> {
    const r = await this.dialogs.open({
      title: 'Clonar repositório',
      fields: [
        { label: 'URL', placeholder: 'https://github.com/usuario/projeto.git' },
        {
          label: 'Pasta de destino (caminho completo)',
          placeholder: '/home/voce/projetos/projeto',
        },
      ],
      confirmText: 'Clonar',
    });
    const [url, dest] = (r?.values ?? []).map((v) => v.trim());
    if (url && dest) await this.store.clone(url, dest);
  }

  protected toggleMenu(event: Event, name: string): void {
    event.stopPropagation();
    this.openMenu.update((m) => (m === name ? undefined : name));
  }

  /** Com um menu aberto, passar o mouse em outro título troca de menu. */
  protected hoverMenu(name: string): void {
    if (this.openMenu() && this.openMenu() !== name && !this.openMenu()?.startsWith('#')) {
      this.openMenu.set(name);
    }
  }

  protected closeMenus(): void {
    this.openMenu.set(undefined);
  }

  protected runItem(item: MenuItem): void {
    this.closeMenus();
    if (!item.disabled) void item.run();
  }

  protected windowAction(action: 'minimize' | 'maximize' | 'close'): void {
    if (!this.inTauri) return;
    const w = getCurrentWindow();
    void (action === 'minimize'
      ? w.minimize()
      : action === 'maximize'
        ? w.toggleMaximize()
        : w.close());
  }

  protected openTab(path: string): void {
    if (this.store.repo()?.path !== path) void this.store.open(path);
  }

  protected closeTab(event: Event, path: string): void {
    event.stopPropagation();
    void this.store.closeTab(path);
  }

  protected closeCurrent(): void {
    const r = this.store.repo();
    if (r) void this.store.closeTab(r.path);
  }

  protected switchBranch(name: string): void {
    this.closeMenus();
    void this.store.switchBranch(name);
  }

  protected canOpenPr(): boolean {
    return !!this.store.forge() && !!this.store.currentBranch();
  }

  /** Abre a página de criar pull request da branch atual no GitHub. */
  protected openPr(): void {
    const forge = this.store.forge();
    const branch = this.store.currentBranch();
    if (forge && branch) {
      void openUrl(`${forge.web_url}/compare/${encodeURIComponent(branch)}?expand=1`);
    }
  }

  protected focusSearch(): void {
    document.querySelector<HTMLInputElement>('#search')?.focus();
  }

  /** Arrasta a divisória entre o grafo e o diff. */
  protected resizeDiff(event: PointerEvent): void {
    const handle = event.currentTarget as HTMLElement;
    const area = handle.parentElement;
    if (!area) return;
    handle.setPointerCapture(event.pointerId);
    const bottom = area.getBoundingClientRect().bottom;
    const move = (e: PointerEvent) => {
      const max = area.clientHeight - 120;
      this.diffHeight.set(Math.round(Math.max(120, Math.min(max, bottom - e.clientY))));
    };
    const up = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', up);
      localStorage.setItem(DIFF_HEIGHT_KEY, String(this.diffHeight()));
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', up);
  }

  protected fetch(): void {
    void this.withAuthRetry(() => this.ipc.call('fetch', { repo: this.repoId() }));
  }

  protected pull(): void {
    void this.withAuthRetry(() => this.ipc.call('pull', { repo: this.repoId() }));
  }

  protected async push(): Promise<void> {
    const w = this.working();
    let force = false;
    if (w && w.behind > 0 && w.ahead > 0) {
      force = await this.dialogs.confirm(
        'A branch divergiu do remoto',
        `Há ${w.behind} commit(s) no remoto que não estão aqui. Normalmente o certo é fazer pull antes.\n` +
          'Forçar o envio (--force-with-lease) substitui o remoto, mas recusa se alguém enviou algo que você ainda não viu.',
        'Forçar envio',
        true,
      );
      if (!force) return;
    }
    await this.store.run(() =>
      this.ipc.call('push', { repo: this.repoId(), forceWithLease: force }),
    );
  }

  protected async stash(): Promise<void> {
    const r = await this.dialogs.open({
      title: 'Guardar alterações (stash)',
      fields: [{ label: 'Descrição (opcional)' }],
      checks: [{ label: 'Incluir arquivos não rastreados', value: true }],
      confirmText: 'Guardar',
    });
    if (!r) return;
    await this.store.run(() =>
      this.ipc.call('stash_push', {
        repo: this.repoId(),
        message: r.values[0] ?? '',
        includeUntracked: r.checks[0],
      }),
    );
  }

  protected async newBranch(): Promise<void> {
    const name = await this.dialogs.prompt(
      'Nova branch a partir do HEAD',
      { label: 'Nome', placeholder: 'feature/minha-mudanca' },
      'Criar e mudar',
    );
    if (name) {
      await this.store.run(() =>
        this.ipc.call('create_branch', { repo: this.repoId(), name, start: 'HEAD', switch: true }),
      );
    }
  }

  /** Conecta a conta do GitHub com um token pessoal, guardado no cofre do sistema. */
  protected async connectGitHub(): Promise<boolean> {
    const forge = this.store.forge();
    if (!forge) return false;
    const r = await this.dialogs.open({
      title: 'Conectar ao GitHub',
      message:
        'Cole um token pessoal (personal access token). Ele fica no cofre de senhas do sistema ' +
        'e é usado para push, pull e fetch por HTTPS e, depois, pelos pull requests.\n' +
        'Token fine-grained: dê acesso ao repositório com "Contents: Read and write" ' +
        'e "Pull requests: Read and write". Token clássico: escopo "repo".',
      help: 'https://github.com/settings/personal-access-tokens/new',
      fields: [{ label: 'Token', placeholder: 'github_pat_… ou ghp_…', secret: true }],
      confirmText: 'Conectar',
    });
    const token = r?.values[0]?.trim();
    if (!token) return false;
    const account = await this.store.run(() =>
      this.ipc.call('forge_login', { host: forge.host, token }),
    );
    if (account) this.store.account.set(account);
    return !!account;
  }

  protected async disconnectGitHub(): Promise<void> {
    const forge = this.store.forge();
    const account = this.store.account();
    if (!forge || !account) return;
    const ok = await this.dialogs.confirm(
      `Desconectar ${account.login}?`,
      'O token é apagado do cofre de senhas do sistema. Ele continua válido no GitHub até você revogá-lo lá.',
      'Desconectar',
      true,
    );
    if (!ok) return;
    await this.store.run(() => this.ipc.call('forge_logout', { host: forge.host }));
    this.store.account.set(undefined);
  }

  /** Erro de login numa operação de rede: conecta a conta e tenta de novo uma vez. */
  private async withAuthRetry(op: () => Promise<unknown>): Promise<void> {
    await this.store.run(op);
    if (this.store.errorCode() !== 'auth' || !this.store.forge() || this.store.account()) return;
    if (await this.connectGitHub()) await this.store.run(op);
  }

  protected async resolvePending(abort: boolean): Promise<void> {
    const op = this.store.status()?.pending;
    if (!op) return;
    if (
      abort &&
      !(await this.dialogs.confirm(
        'Abortar?',
        'O repositório volta ao estado de antes da operação.',
        'Abortar',
        true,
      ))
    ) {
      return;
    }
    await this.store.run(() =>
      this.ipc.call('resolve_pending', { repo: this.repoId(), op, abort }),
    );
  }

  protected async search(event: Event): Promise<void> {
    event.preventDefault();
    const q = this.query().trim();
    if (!q) {
      this.hits.set(undefined);
      return;
    }
    const found = await this.store.run(() =>
      this.ipc.call('graph_search', { repo: this.repoId(), query: q }),
    );
    this.hits.set(found ?? []);
  }

  protected pick(hit: SearchHit): void {
    this.store.jumpTo.set({ index: hit.index });
    this.store.selectedCommit.set(hit.id);
    this.hits.set(undefined);
  }

  protected shortcut(event: KeyboardEvent): void {
    const mod = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (mod && (key === 'k' || key === 'f') && this.store.repo()) {
      event.preventDefault();
      this.focusSearch();
    } else if (mod && key === 'o') {
      event.preventDefault();
      void this.openRepo();
    } else if (mod && key === 'q') {
      event.preventDefault();
      this.windowAction('close');
    } else if (event.key === 'Escape') {
      this.closeMenus();
      this.hits.set(undefined);
    }
  }

  protected date(seconds: number | bigint): string {
    return new Date(Number(seconds) * 1000).toLocaleDateString();
  }
}
