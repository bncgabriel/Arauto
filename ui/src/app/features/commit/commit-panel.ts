import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { openUrl } from '@tauri-apps/plugin-opener';

import type { FileDiff } from '../../core/ipc/bindings/FileDiff';
import type { ResetMode } from '../../core/ipc/bindings/ResetMode';
import { IpcService } from '../../core/ipc/ipc.service';
import { CommitData } from '../../core/repo/commit-data';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';

const RESET_TEXT: Record<ResetMode, string> = {
  soft: 'mantém as alterações no stage',
  mixed: 'mantém as alterações fora do stage',
  hard: 'DESCARTA todas as alterações não commitadas e os commits posteriores',
};

@Component({
  selector: 'app-commit-panel',
  templateUrl: './commit-panel.html',
  styleUrl: './commit-panel.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CommitPanel {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);

  protected readonly data = inject(CommitData);
  protected readonly details = this.data.details;
  protected readonly files = this.data.files;

  /** Primeira linha da mensagem e o resto. */
  protected readonly message = computed(() => {
    const msg = this.details.value()?.message.trim() ?? '';
    const cut = msg.indexOf('\n');
    return cut < 0
      ? { title: msg, body: '' }
      : { title: msg.slice(0, cut), body: msg.slice(cut + 1).trim() };
  });

  /** Commit na página do provedor (GitHub), se o repositório estiver lá. */
  protected readonly webUrl = computed(() => {
    const forge = this.store.forge();
    const id = this.details.value()?.id;
    return forge && id ? `${forge.web_url}/commit/${id}` : undefined;
  });

  protected openWeb(): void {
    const url = this.webUrl();
    if (url) void openUrl(url);
  }

  protected kindOf(diff: FileDiff): string {
    if (diff.old_path && diff.old_path !== diff.path) return 'renamed';
    const first = diff.hunks[0];
    if (first?.header.startsWith('@@ -0,0 ')) return 'added';
    if (first && / \+0,0 @@/.test(first.header)) return 'deleted';
    return 'modified';
  }

  protected kindLetter(kind: string): string {
    return { added: 'A', deleted: 'D', renamed: 'R' }[kind] ?? 'M';
  }

  protected fileName(path: string): string {
    return path.slice(path.lastIndexOf('/') + 1);
  }

  protected dirName(path: string): string {
    const cut = path.lastIndexOf('/');
    return cut < 0 ? '' : path.slice(0, cut);
  }

  protected date(seconds: number | bigint): string {
    return new Date(Number(seconds) * 1000).toLocaleString();
  }

  private ctx(): { repo: number; rev: string } {
    const repo = this.store.repo();
    const rev = this.store.selectedCommit();
    if (!repo || !rev) throw new Error('nenhum commit selecionado');
    return { repo: repo.id, rev };
  }

  protected async createBranch(): Promise<void> {
    const r = await this.dialogs.open({
      title: 'Nova branch a partir deste commit',
      fields: [{ label: 'Nome da branch', placeholder: 'feature/minha-mudanca' }],
      checks: [{ label: 'Mudar para a nova branch', value: true }],
      confirmText: 'Criar',
    });
    const name = r?.values[0]?.trim();
    if (!r || !name) return;
    const { repo, rev } = this.ctx();
    await this.store.run(() =>
      this.ipc.call('create_branch', { repo, name, start: rev, switch: r.checks[0] }),
    );
  }

  protected async createTag(): Promise<void> {
    const r = await this.dialogs.open({
      title: 'Nova tag neste commit',
      fields: [
        { label: 'Nome da tag', placeholder: 'v1.0.0' },
        { label: 'Mensagem (opcional; com mensagem a tag é anotada)', multiline: true },
      ],
      confirmText: 'Criar tag',
    });
    const name = r?.values[0]?.trim();
    if (!r || !name) return;
    const { repo, rev } = this.ctx();
    await this.store.run(() =>
      this.ipc.call('create_tag', { repo, name, rev, message: r.values[1] ?? '' }),
    );
  }

  protected async cherryPick(): Promise<void> {
    const { repo, rev } = this.ctx();
    await this.store.run(() => this.ipc.call('cherry_pick', { repo, rev }));
  }

  protected async revert(): Promise<void> {
    const ok = await this.dialogs.confirm(
      'Reverter commit?',
      'Cria um novo commit que desfaz as mudanças deste, na branch atual.',
      'Reverter',
    );
    if (!ok) return;
    const { repo, rev } = this.ctx();
    await this.store.run(() => this.ipc.call('revert', { repo, rev }));
  }

  protected async checkoutDetached(): Promise<void> {
    const ok = await this.dialogs.confirm(
      'Ir para este commit?',
      'O HEAD fica destacado (fora de qualquer branch). Para guardar commits feitos aqui, crie uma branch depois.',
      'Ir para o commit',
    );
    if (!ok) return;
    const { repo, rev } = this.ctx();
    await this.store.run(() => this.ipc.call('checkout_detached', { repo, rev }));
  }

  protected async reset(mode: ResetMode): Promise<void> {
    const branch = this.store.currentBranch() ?? 'HEAD';
    const ok = await this.dialogs.confirm(
      `Reset ${mode} de ${branch} para este commit?`,
      `A branch passa a apontar para este commit; ${RESET_TEXT[mode]}.` +
        (mode === 'hard' ? ' Isso não pode ser desfeito pelo app.' : ''),
      `Reset ${mode}`,
      mode === 'hard',
    );
    if (!ok) return;
    const { repo, rev } = this.ctx();
    await this.store.run(() => this.ipc.call('reset', { repo, rev, mode }));
  }
}
