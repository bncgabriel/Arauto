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

import type { PendingOp } from './core/ipc/bindings/PendingOp';
import { IpcService } from './core/ipc/ipc.service';
import { AccountsStore } from './core/forge/accounts.store';
import { AvatarCache, initials } from './core/graph/avatars';
import { RateLimitStore } from './core/forge/rate-limit.store';
import { JobsStore } from './core/jobs/jobs.store';
import { AutoFetch } from './core/repo/auto-fetch';
import { TrustStore } from './core/repo/trust.store';
import { RepoStore } from './core/repo/repo.store';
import { undoLabel } from './core/repo/undo-label';
import { DialogHost } from './core/ui/dialog-host/dialog-host';
import { AskpassDialog } from './features/askpass/askpass-dialog';
import { NetworkSettings } from './core/settings/network';
import { SettingsStore } from './core/settings/settings.store';
import { DialogService } from './core/ui/dialog.service';
import { laneFor } from './core/ui/format';
import { ChangesPanel } from './features/changes/changes-panel';
import { AccountDialog } from './features/account/account-dialog';
import { BranchDialog } from './features/branch/branch-dialog';
import { BranchDialogService } from './features/branch/branch-dialog.service';
import { CloneDialog } from './features/clone/clone-dialog';
import { CommitPanel } from './features/commit/commit-panel';
import { DiffPanel } from './features/diff/diff-panel';
import { GraphView } from './features/graph/graph-view';
import { Home } from './features/home/home';
import { IssuesPage } from './features/issues/issues-page';
import { NewIssue } from './features/issues/new-issue';
import { NewPull } from './features/pulls/new-pull';
import { PullsPage } from './features/pulls/pulls-page';
import { PipelinesPage } from './features/pipelines/pipelines-page';
import { MyWork } from './features/work/my-work';
import { ConflictsPage } from './features/conflicts/conflicts-page';
import { PurgePage } from './features/purge/purge-page';
import { RebasePage } from './features/rebase/rebase-page';
import { Palette } from './features/palette/palette';
import { SettingsPage, type SettingsSection } from './features/settings/settings-page';
import { Sidebar } from './features/sidebar/sidebar';
import { ProviderBadge, githubKind } from './core/ui/provider';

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
  imports: [
    IssuesPage,
    NewIssue,
    PullsPage,
    NewPull,
    MyWork,
    ConflictsPage,
    RebasePage,
    PurgePage,
    ProviderBadge,
    GraphView,
    Sidebar,
    ChangesPanel,
    CommitPanel,
    DiffPanel,
    DialogHost,
    AskpassDialog,
    Home,
    CloneDialog,
    BranchDialog,
    Palette,
    SettingsPage,
    AccountDialog,
    PipelinesPage,
  ],
  templateUrl: './app.html',
  styleUrl: './app.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    '(document:keydown)': 'shortcut($event)',
    '(document:click)': 'closeMenus()',
  },
})
export class App {
  protected readonly githubKind = githubKind;
  protected readonly undoLabel = undoLabel;
  private readonly ipc = inject(IpcService);
  private readonly jobs = inject(JobsStore);
  protected readonly rateLimit = inject(RateLimitStore);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);
  protected readonly avatars = inject(AvatarCache);
  protected readonly accounts = inject(AccountsStore);
  protected readonly settings = inject(SettingsStore);
  private readonly autoFetch = inject(AutoFetch);
  private readonly network = inject(NetworkSettings);
  protected readonly trust = inject(TrustStore);

  protected readonly inTauri = this.ipc.available;
  protected readonly info = resource({
    loader: () => (this.inTauri ? this.ipc.call('app_info') : Promise.resolve(undefined)),
  });

  /** Menu aberto: da barra de título ou o seletor de branch. */
  protected readonly openMenu = signal<string | undefined>(undefined);
  /** Altura do diff embaixo do grafo, em px. */
  protected readonly diffHeight = signal(Number(localStorage.getItem(DIFF_HEIGHT_KEY)) || 320);
  protected readonly branchDialog = inject(BranchDialogService);
  protected readonly cloneOpen = signal(false);
  /** Command palette aberta, com o texto inicial. */
  protected readonly palette = signal<string | undefined>(undefined);
  /** Tela de configurações aberta, na seção indicada. */
  protected readonly settingsSection = signal<SettingsSection | undefined>(undefined);
  /** Comandos da palette: os itens dos menus. */
  protected readonly commands = computed(() =>
    this.menus().flatMap((m) =>
      m.items.map((i) => ({ ...i, shortcut: i.shortcut?.replaceAll('+', ' ') })),
    ),
  );

  protected readonly progress = computed(() => {
    const job = this.jobs.active()[0];
    return job ? (job.message ?? job.label) : undefined;
  });
  protected readonly conflictCount = computed(
    () => (this.store.status()?.working.files ?? []).filter((f) => f.conflicted).length,
  );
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
    const undo = this.store.undoState();
    const busy = this.store.busy();
    return [
      {
        label: 'Arquivo',
        items: [
          { label: 'Abrir repositório…', shortcut: 'Ctrl+O', run: () => this.openRepo() },
          { label: 'Clonar…', shortcut: 'Ctrl+Shift+O', run: () => this.cloneRepo() },
          { label: 'Novo repositório…', shortcut: 'Ctrl+Alt+N', run: () => this.initRepo() },
          { label: 'Configurações', shortcut: 'Ctrl+,', run: () => this.openSettings() },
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
          {
            label: undoLabel('Desfazer', undo.undo),
            shortcut: 'Ctrl+Z',
            disabled: !undo.undo || busy,
            run: () => this.store.undo(),
          },
          {
            label: undoLabel('Refazer', undo.redo),
            shortcut: 'Ctrl+Shift+Z',
            disabled: !undo.redo || busy,
            run: () => this.store.undo(true),
          },
          { label: 'Buscar e comandos', shortcut: 'Ctrl+K', run: () => this.openPalette() },
          { label: 'Alternar repositório', shortcut: 'Ctrl+P', run: () => this.openPalette() },
        ],
      },
      {
        label: 'Repositório',
        items: [
          { label: 'Fetch', disabled: !repo, run: () => this.fetch() },
          { label: 'Pull', disabled: !repo, run: () => this.pull() },
          { label: 'Push', disabled: !repo, run: () => this.push() },
          {
            label: 'Nova branch…',
            shortcut: 'Ctrl+B',
            disabled: !repo,
            run: () => this.newBranch(),
          },
          {
            label: 'Guardar alterações (stash)…',
            disabled: !this.store.changeCount(),
            run: () => this.stash(),
          },
          {
            label: 'Rebase interativo…',
            disabled: !repo || !this.store.currentBranch() || !!this.store.status()?.pending,
            run: () => this.store.startRebase(),
          },
          {
            label: 'Remover arquivo do histórico…',
            disabled: !repo,
            run: () => this.store.startPurge(),
          },
          {
            label: 'Criar pull request…',
            disabled: !this.canOpenPr(),
            run: () => void this.openPr(),
          },
          {
            label: 'Ver pull requests',
            disabled: !forge,
            run: () => this.store.view.set('pulls'),
          },
          {
            label: 'Ver pipelines (CI)',
            disabled: !forge,
            run: () => this.store.view.set('pipelines'),
          },
          {
            label: 'Ver issues',
            disabled: !forge,
            run: () => this.store.view.set('issues'),
          },
          {
            label: 'Meu trabalho',
            run: () => this.store.view.set('work'),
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
            label:
              this.avatars.choice() === 'on'
                ? 'Esconder fotos dos autores'
                : 'Mostrar fotos dos autores',
            run: () => this.avatars.choose(this.avatars.choice() !== 'on'),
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
    void this.accounts.load();
    // Repositório pedido na linha de comando; senão, as abas da última sessão.
    void this.ipc.call('startup_repo').then((path) => {
      if (path) void this.store.open(path);
      else if (this.settings.value().reopenTabs) void this.store.restoreSession();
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

  protected cloneRepo(): void {
    this.settingsSection.set(undefined);
    this.cloneOpen.set(true);
  }

  protected openPalette(initial = ''): void {
    this.closeMenus();
    this.palette.set(initial);
  }

  protected openSettings(section: SettingsSection = 'geral'): void {
    this.closeMenus();
    this.settingsSection.set(section);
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

  protected readonly lane = laneFor;

  protected openTab(path: string): void {
    this.settingsSection.set(undefined);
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

  /** Abre o formulário de pull request da branch atual (conecta a conta antes, se faltar). */
  protected async openPr(): Promise<void> {
    if (!this.store.forge() || !this.store.currentBranch()) return;
    if (!this.store.account() && !(await this.accounts.connect())) return;
    this.store.view.set('new-pull');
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
    const prune = this.settings.value().prune;
    void this.withAuthRetry(() => this.ipc.call('fetch', { repo: this.repoId(), prune }));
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

  /** Nova branch a partir do HEAD, com os padrões de nome. */
  protected newBranch(type?: string): void {
    if (!this.store.repo()) return;
    const branch = this.store.currentBranch();
    this.branchDialog.open({
      start: 'HEAD',
      startLabel: branch ? `HEAD (${branch})` : 'HEAD',
      type,
    });
  }

  protected async trustOpenRepo(): Promise<void> {
    const r = this.store.repo();
    if (r) await this.trust.trust(r.path);
  }

  protected connectGitHub(): Promise<boolean> {
    return this.accounts.connect();
  }

  protected disconnectGitHub(): Promise<void> {
    return this.accounts.disconnect();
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

  protected shortcut(event: KeyboardEvent): void {
    const mod = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    const take = (fn: () => unknown) => {
      event.preventDefault();
      void fn();
    };
    const typing =
      event.target instanceof HTMLElement &&
      (event.target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName));
    if (mod && key === 'z' && !typing && this.store.repo())
      take(() => this.store.undo(event.shiftKey));
    else if (mod && key === 'y' && !typing && this.store.repo()) take(() => this.store.undo(true));
    else if (mod && (key === 'k' || key === 'p')) take(() => this.openPalette());
    else if (mod && event.shiftKey && key === 'o') take(() => this.cloneRepo());
    else if (mod && event.altKey && key === 'n') take(() => this.initRepo());
    else if (mod && key === 'o') take(() => this.openRepo());
    else if (mod && key === 'b' && this.store.repo()) take(() => this.newBranch());
    else if (mod && key === ',') take(() => this.openSettings());
    else if (mod && key === 'q') take(() => this.windowAction('close'));
    else if (mod && /^[1-9]$/.test(event.key)) {
      const tab = this.store.tabs()[Number(event.key) - 1];
      if (tab) take(() => this.openTab(tab.path));
    } else if (event.key === 'Escape') this.closeMenus();
  }

  protected date(seconds: number | bigint): string {
    return new Date(Number(seconds) * 1000).toLocaleDateString();
  }
}
