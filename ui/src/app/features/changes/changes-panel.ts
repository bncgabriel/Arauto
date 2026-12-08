import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  resource,
  signal,
} from '@angular/core';

import type { ChangeKind } from '../../core/ipc/bindings/ChangeKind';
import type { FileChange } from '../../core/ipc/bindings/FileChange';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { identityOf, signOf } from '../../core/settings/profiles';
import { SettingsStore } from '../../core/settings/settings.store';
import { DialogService } from '../../core/ui/dialog.service';

/** Tamanho recomendado do resumo do commit. */
export const SUMMARY_LIMIT = 72;

/** Separa a mensagem em resumo (primeira linha) e descrição. */
export function splitMessage(message: string): { summary: string; body: string } {
  const [summary = '', ...rest] = message.replace(/\r\n/g, '\n').split('\n');
  return { summary: summary.trim(), body: rest.join('\n').replace(/^\n+/, '').trimEnd() };
}

/** Junta resumo e descrição com a linha em branco que o git espera. */
export function joinMessage(summary: string, body: string): string {
  const s = summary.trim();
  const b = body.trim();
  return b ? `${s}\n\n${b}` : s;
}

const SIGN_LABEL: Record<string, string> = {
  ssh: 'Assinar com chave SSH',
  x509: 'Assinar com certificado X.509',
  openpgp: 'Assinar com chave GPG',
};

const KIND_LABEL: Record<ChangeKind, string> = {
  added: 'A',
  modified: 'M',
  deleted: 'D',
  renamed: 'R',
  copied: 'C',
  type_changed: 'T',
  untracked: 'U',
};

@Component({
  selector: 'app-changes-panel',
  templateUrl: './changes-panel.html',
  styleUrl: './changes-panel.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ChangesPanel {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);
  private readonly appSettings = inject(SettingsStore);
  protected readonly runHooks = computed(() => this.appSettings.value().runHooks);

  protected readonly summary = signal('');
  protected readonly body = signal('');
  protected readonly amend = signal(false);
  protected readonly limit = SUMMARY_LIMIT;

  /** Assinatura e hooks do repositório. */
  protected readonly settings = resource({
    params: () => this.store.repo()?.id,
    loader: ({ params }) => this.ipc.call('commit_settings', { repo: params }),
  });
  /** Marcado pela pessoa; sem escolha, segue `commit.gpgsign`. */
  private readonly signChoice = signal<boolean | undefined>(undefined);
  /** Perfil das configurações que vale para este repositório. */
  protected readonly profile = computed(() => this.appSettings.profileFor(this.store.repo()?.path));
  protected readonly sign = computed(
    () => this.signChoice() ?? signOf(this.profile()) ?? this.settings.value()?.sign ?? false,
  );
  protected readonly signLabel = computed(
    () =>
      SIGN_LABEL[this.profile()?.signFormat || (this.settings.value()?.sign_format ?? 'openpgp')] ??
      'Assinar o commit',
  );

  private readonly files = computed(() => this.store.status()?.working.files ?? []);
  protected readonly conflicted = computed(() => this.files().filter((f) => f.conflicted));
  protected readonly unstaged = computed(() =>
    this.files().filter((f) => !f.conflicted && f.unstaged),
  );
  protected readonly staged = computed(() => this.files().filter((f) => !f.conflicted && f.staged));

  constructor() {
    // Ao ligar o amend, traz a mensagem do último commit.
    effect(async () => {
      const repo = this.store.repo();
      if (!this.amend() || !repo) return;
      const msg = await this.store.run(() =>
        this.ipc.call('last_commit_message', { repo: repo.id }),
      );
      if (msg !== undefined && !this.summary().trim() && !this.body().trim()) {
        const { summary, body } = splitMessage(msg);
        this.summary.set(summary);
        this.body.set(body);
      }
    });
    // Arquivo selecionado sumiu da lista (commitado, descartado): limpa a seleção.
    effect(() => {
      const sel = this.store.selectedChange();
      if (!sel) return;
      const still = this.files().some(
        (f) => f.path === sel.path && (sel.staged ? !!f.staged : !!f.unstaged || f.conflicted),
      );
      if (!still) this.store.selectedChange.set(undefined);
    });
  }

  protected kind(k: ChangeKind | undefined): string {
    return k ? KIND_LABEL[k] : '';
  }

  protected isSelected(f: FileChange, staged: boolean): boolean {
    const s = this.store.selectedChange();
    return !!s && s.path === f.path && s.staged === staged;
  }

  protected select(f: FileChange, staged: boolean): void {
    this.store.selectedChange.set({
      path: f.path,
      staged,
      untracked: !staged && f.unstaged === 'untracked',
    });
  }

  private repoId(): number {
    const r = this.store.repo();
    if (!r) throw new Error('nenhum repositório aberto');
    return r.id;
  }

  protected stage(paths: string[]): void {
    if (paths.length)
      void this.store.run(() => this.ipc.call('stage_paths', { repo: this.repoId(), paths }));
  }

  protected unstage(paths: string[]): void {
    if (paths.length)
      void this.store.run(() => this.ipc.call('unstage_paths', { repo: this.repoId(), paths }));
  }

  protected async discard(files: FileChange[]): Promise<void> {
    if (!files.length) return;
    const untracked = files.filter((f) => f.unstaged === 'untracked').map((f) => f.path);
    const tracked = files.filter((f) => f.unstaged !== 'untracked').map((f) => f.path);
    const what = files.length === 1 ? files[0].path : `${files.length} arquivos`;
    const ok = await this.dialogs.confirm(
      'Descartar alterações?',
      `As alterações em ${what} serão perdidas.` +
        (untracked.length ? ' Arquivos não rastreados serão apagados.' : '') +
        ' Isso não pode ser desfeito.',
      'Descartar',
      true,
    );
    if (ok)
      await this.store.run(() =>
        this.ipc.call('discard_paths', { repo: this.repoId(), tracked, untracked }),
      );
  }

  protected async ignore(f: FileChange): Promise<void> {
    const pattern = await this.dialogs.prompt(
      'Ignorar arquivo',
      { label: 'Padrão para o .gitignore', value: f.path },
      'Ignorar',
    );
    if (pattern)
      await this.store.run(() => this.ipc.call('ignore_pattern', { repo: this.repoId(), pattern }));
  }

  protected setSign(on: boolean): void {
    this.signChoice.set(on);
  }

  protected canCommit(): boolean {
    return (
      !!this.summary().trim() && (this.staged().length > 0 || this.amend()) && !this.store.busy()
    );
  }

  /** Faz o commit e, se pedido, o push da branch. */
  protected async commit(push = false): Promise<void> {
    if (!this.canCommit()) return;
    const sign = this.sign();
    const done = await this.store.run(async () => {
      await this.ipc.call('commit', {
        repo: this.repoId(),
        message: joinMessage(this.summary(), this.body()),
        amend: this.amend(),
        // Só passa a escolha quando difere da configuração do repositório.
        sign: sign === (this.settings.value()?.sign ?? false) ? null : sign,
        verify: this.appSettings.value().runHooks,
        identity: identityOf(this.profile()),
      });
      return true;
    });
    if (!done) return;
    this.summary.set('');
    this.body.set('');
    this.amend.set(false);
    if (push) {
      await this.store.run(() =>
        this.ipc.call('push', { repo: this.repoId(), forceWithLease: false }),
      );
    }
  }

  protected commitKey(event: KeyboardEvent): void {
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      void this.commit();
    }
  }

  protected paths(files: FileChange[]): string[] {
    return files.map((f) => f.path);
  }
}
