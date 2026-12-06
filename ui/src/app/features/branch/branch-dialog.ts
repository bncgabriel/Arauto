import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  afterNextRender,
  computed,
  inject,
  output,
  signal,
  viewChild,
} from '@angular/core';

import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { SettingsStore } from '../../core/settings/settings.store';
import { BranchDialogService } from './branch-dialog.service';

/** Caracteres que o git não aceita em nomes de branch. */
const INVALID = /[\s~^:?*[\\]|\.\.|@\{|\/\/|^\/|\/$|\.lock$|^-|\.$/;

/**
 * Nova branch com os padrões de nome (feature/, fix/…): escolher o tipo
 * preenche o nome, que continua editável.
 */
@Component({
  selector: 'app-branch-dialog',
  templateUrl: './branch-dialog.html',
  styleUrl: './branch-dialog.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { '(document:keydown.escape)': 'dialog.close()' },
})
export class BranchDialog {
  private readonly ipc = inject(IpcService);
  protected readonly store = inject(RepoStore);
  protected readonly settings = inject(SettingsStore);
  protected readonly dialog = inject(BranchDialogService);

  /** Pede a tela de configurações, na seção dos padrões. */
  readonly editPatterns = output();

  private readonly input = viewChild.required<ElementRef<HTMLInputElement>>('nameInput');

  protected readonly req = computed(() => this.dialog.request());
  protected readonly type = signal<string | undefined>(
    this.dialog.request()?.type ?? this.settings.value().defaultType,
  );
  protected readonly name = signal(this.initialName(this.type()));
  protected readonly switchTo = signal(true);

  protected readonly error = computed(() => {
    const n = this.name().trim();
    if (!n) return '';
    if (INVALID.test(n)) return 'Nome inválido para o git (espaços, "..", "~", ":" e afins).';
    if ((this.store.status()?.refs ?? []).some((r) => r.kind === 'local' && r.name === n)) {
      return 'Já existe uma branch local com esse nome.';
    }
    return '';
  });

  constructor() {
    afterNextRender(() => {
      const el = this.input().nativeElement;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    });
  }

  protected pick(type: string | undefined): void {
    this.type.set(type);
    this.name.set(this.initialName(type));
    const el = this.input().nativeElement;
    el.focus();
    queueMicrotask(() => el.setSelectionRange(el.value.length, el.value.length));
  }

  private initialName(type: string | undefined): string {
    const repo = this.store.repo()?.name ?? '';
    return type ? this.settings.branchName(type, repo) : '';
  }

  protected async create(): Promise<void> {
    const req = this.req();
    const repo = this.store.repo();
    const name = this.name().trim();
    if (!req || !repo || !name || this.error()) return;
    const ok = await this.store.run(async () => {
      await this.ipc.call('create_branch', {
        repo: repo.id,
        name,
        start: req.start,
        switch: this.switchTo(),
      });
      return true;
    });
    if (ok) this.dialog.close();
  }
}
