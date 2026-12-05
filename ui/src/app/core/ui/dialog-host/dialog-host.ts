import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  effect,
  inject,
  viewChild,
} from '@angular/core';

import { openUrl } from '@tauri-apps/plugin-opener';

import { DialogService } from '../dialog.service';

@Component({
  selector: 'app-dialog-host',
  templateUrl: './dialog-host.html',
  styleUrl: './dialog-host.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { '(document:keydown.escape)': 'cancel()' },
})
export class DialogHost {
  protected readonly dialogs = inject(DialogService);
  private readonly form = viewChild<ElementRef<HTMLFormElement>>('form');

  constructor() {
    // Foco no primeiro campo (ou no botão) quando abre.
    effect(() => {
      const form = this.form()?.nativeElement;
      if (!form) return;
      queueMicrotask(() =>
        form.querySelector<HTMLElement>('input, textarea, button[type=submit]')?.focus(),
      );
    });
  }

  protected submit(event: Event): void {
    event.preventDefault();
    const form = event.target as HTMLFormElement;
    const values = Array.from(form.querySelectorAll<HTMLInputElement>('[data-field]')).map(
      (i) => i.value,
    );
    const checks = Array.from(form.querySelectorAll<HTMLInputElement>('[data-check]')).map(
      (i) => i.checked,
    );
    this.dialogs.close({ values, checks });
  }

  protected keydown(event: KeyboardEvent): void {
    // Ctrl/Cmd+Enter confirma também em campos de várias linhas.
    if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      (event.currentTarget as HTMLFormElement).requestSubmit();
    }
  }

  /** Só links https; o resto não sai do app. */
  protected openHelp(url: string): void {
    if (url.startsWith('https://')) void openUrl(url);
  }

  protected cancel(): void {
    if (this.dialogs.current()) this.dialogs.close(undefined);
  }
}
