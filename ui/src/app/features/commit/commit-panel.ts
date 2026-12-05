import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  resource,
  signal,
} from '@angular/core';

import type { ResetMode } from '../../core/ipc/bindings/ResetMode';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { DialogService } from '../../core/ui/dialog.service';
import { DiffView } from '../diff/diff-view';

const RESET_TEXT: Record<ResetMode, string> = {
  soft: 'mantém as alterações no stage',
  mixed: 'mantém as alterações fora do stage',
  hard: 'DESCARTA todas as alterações não commitadas e os commits posteriores',
};

@Component({
  selector: 'app-commit-panel',
  imports: [DiffView],
  templateUrl: './commit-panel.html',
  styleUrl: './commit-panel.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CommitPanel {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  protected readonly store = inject(RepoStore);

  protected readonly selectedFile = signal<string | undefined>(undefined);

  // Comparado por valor: o resumo do repositório é trocado a cada atualização
  // do grafo, e isso não pode recarregar (e esvaziar) o painel do mesmo commit.
  private readonly params = computed(
    () => {
      const repo = this.store.repo();
      const commit = this.store.selectedCommit();
      return repo && commit ? { repo: repo.id, commit } : undefined;
    },
    { equal: (a, b) => a?.repo === b?.repo && a?.commit === b?.commit },
  );

  protected readonly details = resource({
    params: () => this.params(),
    loader: ({ params }) => this.ipc.call('commit_details', params),
  });

  protected readonly files = resource({
    params: () => this.params(),
    loader: async ({ params }) => {
      const files = await this.ipc.call('commit_diff', params);
      this.selectedFile.set(files[0]?.path);
      return files;
    },
  });

  protected readonly fileDiff = computed(() =>
    this.files.value()?.find((f) => f.path === this.selectedFile()),
  );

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
      'Fazer checkout deste commit?',
      'O HEAD fica destacado (fora de qualquer branch). Para guardar commits feitos aqui, crie uma branch depois.',
      'Checkout',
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
