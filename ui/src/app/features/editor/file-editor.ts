import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  afterNextRender,
  computed,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import type { EditorView } from '@codemirror/view';

import { IpcError, IpcService } from '../../core/ipc/ipc.service';
import { DialogService } from '../../core/ui/dialog.service';
import {
  type EditBuffer,
  afterSave,
  isDirty,
  normalizeEol,
  openBuffer,
  withEdit,
} from './edit-buffer';
import { languageFor } from './editor-language';

/**
 * Editor de um arquivo da árvore de trabalho (CodeMirror, carregado só ao
 * abrir). Quem usa decide quando fechar: o editor só avisa o pedido e se há
 * alterações não salvas.
 */
@Component({
  selector: 'app-file-editor',
  templateUrl: './file-editor.html',
  styleUrl: './file-editor.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class FileEditor {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  private readonly host = viewChild.required<ElementRef<HTMLElement>>('host');

  readonly repo = input.required<number>();
  readonly path = input.required<string>();

  /** Gravou com sucesso. */
  readonly saved = output<void>();
  /** Mudou o estado "com alterações não salvas". */
  readonly dirtyChange = output<boolean>();
  /** Pediu para fechar o editor (o pai confirma se houver alterações). */
  readonly closeRequest = output<void>();

  private view: EditorView | undefined;
  private readonly buffer = signal<EditBuffer | undefined>(undefined);
  protected readonly loading = signal(true);
  protected readonly saving = signal(false);
  protected readonly error = signal<string | undefined>(undefined);
  protected readonly justSaved = signal(false);

  protected readonly dirty = computed(() => {
    const b = this.buffer();
    return !!b && isDirty(b);
  });
  protected readonly canSave = computed(() => this.dirty() && !this.saving());

  constructor() {
    const destroyed = inject(DestroyRef);
    destroyed.onDestroy(() => this.view?.destroy());
    afterNextRender(() => void this.start());

    // Fechar a janela com alterações pendentes pede confirmação.
    if (this.ipc.available) {
      const unlisten = import('@tauri-apps/api/window').then(({ getCurrentWindow }) =>
        getCurrentWindow().onCloseRequested(async (ev) => {
          if (!this.dirty()) return;
          const leave = await this.dialogs.confirm(
            'Sair sem salvar?',
            'O arquivo aberto no editor tem alterações não salvas.',
            'Sair sem salvar',
            true,
          );
          if (!leave) ev.preventDefault();
        }),
      );
      destroyed.onDestroy(() => void unlisten.then((fn) => fn()).catch(() => undefined));
    }
  }

  private async start(): Promise<void> {
    try {
      const raw = await this.ipc.call('read_worktree_file', {
        repo: this.repo(),
        path: this.path(),
      });
      const buffer = openBuffer(raw);
      const { createEditor } = await import('./cm-setup');
      this.view = await createEditor(
        this.host().nativeElement,
        buffer.saved,
        languageFor(this.path()),
        {
          change: (text) => {
            const before = this.dirty();
            this.justSaved.set(false);
            this.buffer.update((b) => b && withEdit(b, text));
            if (before !== this.dirty()) this.dirtyChange.emit(this.dirty());
          },
          save: () => void this.save(),
        },
      );
      this.buffer.set(buffer);
      this.view.focus();
    } catch (e) {
      this.error.set(e instanceof IpcError ? e.message : String(e));
    } finally {
      this.loading.set(false);
    }
  }

  async save(): Promise<void> {
    const b = this.buffer();
    if (!b || !isDirty(b) || this.saving()) return;
    this.saving.set(true);
    this.error.set(undefined);
    const text = b.current;
    try {
      await this.ipc.call('write_worktree_file', {
        repo: this.repo(),
        path: this.path(),
        contents: normalizeEol(text),
      });
      this.buffer.update((cur) => cur && afterSave(cur, text));
      this.justSaved.set(true);
      if (!this.dirty()) this.dirtyChange.emit(false);
      this.saved.emit();
    } catch (e) {
      this.error.set(e instanceof IpcError ? e.message : String(e));
    } finally {
      this.saving.set(false);
    }
  }

  protected requestClose(): void {
    this.closeRequest.emit();
  }
}
