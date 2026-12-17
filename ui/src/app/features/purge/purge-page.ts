import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';

import type { PurgeBackup } from '../../core/ipc/bindings/PurgeBackup';
import type { PurgeOutcome } from '../../core/ipc/bindings/PurgeOutcome';
import type { PurgePreview } from '../../core/ipc/bindings/PurgePreview';
import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import {
  BLOCKER_TEXT,
  canConfirm,
  canReview,
  canStart,
  canUntrack,
  pushTargets,
  refsSummary,
  type PurgeStep,
} from './purge-model';

/**
 * Assistente que remove um arquivo (um `.env` commitado, por exemplo) de todo
 * o histórico. Segredo primeiro, prévia, confirmação digitada, backup e, só por
 * ação explícita, o envio de cada branch.
 */
@Component({
  selector: 'app-purge-page',
  templateUrl: './purge-page.html',
  styleUrl: './purge-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PurgePage {
  private readonly ipc = inject(IpcService);
  protected readonly store = inject(RepoStore);
  protected readonly blockerText = BLOCKER_TEXT;

  protected readonly step = signal<PurgeStep>('secret');
  protected readonly path = signal(this.store.purgePath() ?? '');
  protected readonly secretAcknowledged = signal(false);
  protected readonly preview = signal<PurgePreview | undefined>(undefined);
  protected readonly typed = signal('');
  protected readonly outcome = signal<PurgeOutcome | undefined>(undefined);
  protected readonly backups = signal<PurgeBackup[]>([]);
  protected readonly pushed = signal<ReadonlySet<string>>(new Set());
  protected readonly cleaned = signal<string[] | undefined>(undefined);
  protected readonly untracked = signal(false);

  protected readonly canReview = computed(() => canReview(this.path(), this.secretAcknowledged()));
  protected readonly canStart = computed(() => canStart(this.preview()));
  protected readonly canUntrack = computed(() => canUntrack(this.preview()));
  protected readonly canConfirm = computed(
    () => this.canStart() && canConfirm(this.path().trim(), this.typed()),
  );
  protected readonly summary = computed(() => refsSummary(this.preview()?.refs ?? []));
  protected readonly targets = computed(() => pushTargets(this.outcome()?.refs ?? []));
  protected readonly backup = computed(() => {
    const id = this.outcome()?.backup;
    return id ? this.backups().find((b) => b.id === id) : this.backups()[0];
  });

  constructor() {
    void this.loadBackups();
  }

  private async loadBackups(): Promise<void> {
    const repo = this.store.repo();
    if (!repo) return;
    try {
      this.backups.set(await this.ipc.call('history_purge_backups', { repo: repo.id }));
    } catch {
      this.backups.set([]);
    }
  }

  protected setPath(value: string): void {
    this.path.set(value);
    this.preview.set(undefined);
    this.typed.set('');
  }

  protected async review(): Promise<void> {
    const repo = this.store.repo();
    if (!repo || !this.canReview()) return;
    const path = this.path().trim();
    const result = await this.store.run(() =>
      this.ipc.call('history_purge_preview', { repo: repo.id, path }),
    );
    if (!result) return;
    this.path.set(path);
    this.preview.set(result);
    this.typed.set('');
    this.step.set('preview');
  }

  protected async untrack(): Promise<void> {
    const repo = this.store.repo();
    if (!repo || !this.canUntrack()) return;
    const path = this.path();
    const ok = await this.store.run(async () => {
      await this.ipc.call('history_purge_untrack', { repo: repo.id, path });
      return true;
    });
    if (ok) {
      this.untracked.set(true);
      await this.store.reloadStatus();
    }
  }

  protected async start(): Promise<void> {
    const repo = this.store.repo();
    if (!repo || !this.canConfirm()) return;
    const result = await this.store.run(() =>
      this.ipc.call('history_purge', { repo: repo.id, path: this.path(), confirm: this.typed() }),
    );
    if (!result) return;
    this.outcome.set(result);
    this.pushed.set(new Set());
    this.cleaned.set(undefined);
    this.step.set('done');
    await this.loadBackups();
    await this.store.reloadStatus();
  }

  protected async push(branch: string, remote: string): Promise<void> {
    const repo = this.store.repo();
    if (!repo) return;
    const ok = await this.store.run(async () => {
      await this.ipc.call('history_purge_push', { repo: repo.id, branch, remote });
      return true;
    });
    if (ok) this.pushed.update((s) => new Set(s).add(branch));
  }

  protected async undo(id: string): Promise<void> {
    const repo = this.store.repo();
    if (!repo) return;
    const ok = await this.store.run(async () => {
      await this.ipc.call('history_purge_undo', { repo: repo.id, backup: id });
      return true;
    });
    if (!ok) return;
    await this.loadBackups();
    await this.store.reloadStatus();
    if (this.outcome()?.backup === id) this.close();
  }

  protected async cleanup(id: string): Promise<void> {
    const repo = this.store.repo();
    if (!repo) return;
    const result = await this.store.run(() =>
      this.ipc.call('history_purge_cleanup', { repo: repo.id, backup: id }),
    );
    if (!result) return;
    this.cleaned.set(result.remaining);
    await this.loadBackups();
  }

  protected back(): void {
    this.step.set(this.step() === 'confirm' ? 'preview' : 'secret');
  }

  protected close(): void {
    this.store.purgePath.set(undefined);
    this.store.view.set('history');
  }
}
