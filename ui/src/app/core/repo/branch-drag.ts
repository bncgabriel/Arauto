import { Injectable, inject, signal } from '@angular/core';

import { IpcService } from '../ipc/ipc.service';
import { DialogService } from '../ui/dialog.service';
import { previewMessage } from './merge-preview';
import { RepoStore } from './repo.store';

const MIME = 'application/x-arauto-branch';

/**
 * Arrastar uma branch sobre outra para fazer merge: qualquer branch (local
 * ou remota) pode ser arrastada; só branch local recebe. Usado pela lateral
 * e pelas etiquetas do grafo.
 */
@Injectable({ providedIn: 'root' })
export class BranchDrag {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  private readonly store = inject(RepoStore);

  /** Branch sendo arrastada agora. */
  readonly dragging = signal<string | undefined>(undefined);

  isBranch(name: string): boolean {
    return (this.store.status()?.refs ?? []).some(
      (r) => r.name === name && (r.kind === 'local' || r.kind === 'remote'),
    );
  }

  isLocal(name: string): boolean {
    return (this.store.status()?.refs ?? []).some((r) => r.name === name && r.kind === 'local');
  }

  /** Destino válido para o que está sendo arrastado. */
  accepts(target: string): boolean {
    const source = this.dragging();
    return !!source && source !== target && this.isLocal(target);
  }

  start(event: DragEvent, name: string): void {
    if (!this.isBranch(name) || !event.dataTransfer) return;
    event.dataTransfer.setData(MIME, name);
    event.dataTransfer.setData('text/plain', name);
    event.dataTransfer.effectAllowed = 'move';
    this.dragging.set(name);
  }

  end(): void {
    this.dragging.set(undefined);
  }

  over(event: DragEvent, target: string): void {
    if (!this.accepts(target)) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
  }

  async drop(event: DragEvent, target: string): Promise<void> {
    const source = event.dataTransfer?.getData(MIME) || this.dragging();
    if (!source || !this.accepts(target)) return;
    event.preventDefault();
    this.end();
    await this.mergeInto(source, target);
  }

  /** Confirma e faz o merge de `source` em `target`, com push opcional. */
  async mergeInto(source: string, target: string): Promise<void> {
    const repo = this.store.repo();
    if (!repo) return;
    const switching = this.store.currentBranch() !== target;
    const preview = await this.ipc
      .call('merge_preview', { repo: repo.id, ours: target, theirs: source })
      .catch(() => undefined);
    const verdict = previewMessage(preview);
    const r = await this.dialogs.open({
      title: `Merge de ${source} em ${target}`,
      message:
        (switching ? `O Arauto troca para ${target} (git switch) antes do merge.\n` : '') +
        'Se houver conflito, o merge para para você resolver e nada é enviado.' +
        (verdict ? `\n${verdict}` : ''),
      fields: [],
      checks: [
        { label: 'Sempre criar um commit de merge (--no-ff)', value: true },
        { label: `Enviar ${target} para o remoto depois (push)`, value: false },
      ],
      confirmText: 'Fazer merge',
    });
    if (!r) return;
    await this.store.run(() =>
      this.ipc.call('merge_into', {
        repo: repo.id,
        target,
        source,
        noFf: r.checks[0] ?? true,
        push: r.checks[1] ?? false,
      }),
    );
  }
}
