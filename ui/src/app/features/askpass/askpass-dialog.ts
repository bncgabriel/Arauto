import { ChangeDetectionStrategy, Component, effect, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';

import { AskpassService } from './askpass.service';

@Component({
  selector: 'app-askpass-dialog',
  imports: [FormsModule],
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    '(document:keydown.escape)': 'cancel()',
  },
  template: `
    @if (askpass.current(); as req) {
      <div class="backdrop">
        <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="askpass-title">
          <h2 id="askpass-title">Autenticação</h2>
          <p class="prompt">{{ req.prompt }}</p>
          @if (req.confirm) {
            <div class="actions">
              <button type="button" (click)="cancel()">Cancelar</button>
              <button type="button" (click)="submit('no')">Não</button>
              <button type="button" class="primary" (click)="submit('yes')">Sim</button>
            </div>
          } @else {
            <form (ngSubmit)="submit(answer())">
              <input
                [type]="req.secret ? 'password' : 'text'"
                [ngModel]="answer()"
                (ngModelChange)="answer.set($event)"
                name="answer"
                autocomplete="off"
              />
              <div class="actions">
                <button type="button" (click)="cancel()">Cancelar</button>
                <button type="submit" class="primary">Responder</button>
              </div>
            </form>
          }
        </div>
      </div>
    }
  `,
  styles: `
    .backdrop {
      position: fixed;
      inset: 0;
      z-index: 60;
      display: grid;
      place-items: center;
      background: rgba(0, 0, 0, 0.45);
    }
    .dialog {
      width: min(440px, calc(100vw - 32px));
      padding: 20px;
      border-radius: 8px;
      background: var(--surface, #1e1e1e);
      color: var(--text, #f0f0f0);
      border: 1px solid var(--border, #333);
      display: flex;
      flex-direction: column;
      gap: 12px;
    }
    h2 {
      margin: 0;
      font-size: 1rem;
    }
    .prompt {
      margin: 0;
      font-size: 0.9rem;
      white-space: pre-wrap;
      word-break: break-word;
    }
    input {
      width: 100%;
      box-sizing: border-box;
      padding: 8px 10px;
      border-radius: 4px;
      border: 1px solid var(--border, #444);
      background: var(--bg, #121212);
      color: inherit;
    }
    .actions {
      display: flex;
      justify-content: flex-end;
      gap: 8px;
      margin-top: 12px;
    }
  `,
})
export class AskpassDialog {
  protected readonly askpass = inject(AskpassService);
  protected readonly answer = signal('');

  constructor() {
    effect(() => {
      this.askpass.current();
      this.answer.set('');
    });
  }

  protected submit(value: string): void {
    void this.askpass.reply(value);
  }

  protected cancel(): void {
    void this.askpass.reply(null);
  }
}
