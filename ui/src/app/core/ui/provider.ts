import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

/** Onde fica a conta ou o repositório. */
export type ProviderKind = 'github' | 'github-server' | 'gitlab' | 'gitlab-server';

export const PROVIDER_NAMES: Record<ProviderKind, string> = {
  github: 'GitHub',
  'github-server': 'GitHub Self-Hosted',
  gitlab: 'GitLab',
  'gitlab-server': 'GitLab Self-Managed',
};

/** Provedor de um host do GitHub: github.com ou uma instância própria. */
export function githubKind(host: string | undefined): ProviderKind {
  return !host || host === 'github.com' ? 'github' : 'github-server';
}

/** Aceita os valores antigos gravados como texto ("GitHub.com"). */
export function asProviderKind(value: unknown): ProviderKind | undefined {
  if (typeof value !== 'string') return undefined;
  if (value in PROVIDER_NAMES) return value as ProviderKind;
  if (value.toLowerCase() === 'github.com') return 'github';
  return undefined;
}

/** Ícone do provedor seguido do nome; `name="false"` mostra só o ícone. */
@Component({
  selector: 'app-provider',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (github()) {
      <svg viewBox="0 0 16 16" aria-hidden="true" [attr.width]="size()" [attr.height]="size()">
        <path
          fill="currentColor"
          d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 0 .67.01 1.3.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8Z"
        />
      </svg>
    } @else {
      <svg viewBox="0 0 16 16" aria-hidden="true" [attr.width]="size()" [attr.height]="size()">
        <path fill="#e24329" d="M8 15 1 9.6 2.6 1.8 5.1 7h5.8l2.5-5.2L15 9.6Z" />
        <path fill="#fc6d26" d="M8 15 5.1 7h5.8Z" />
      </svg>
    }
    @if (name()) {
      <span class="name">{{ label() }}</span>
    }
  `,
  styles: `
    :host {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      vertical-align: middle;
    }
    svg {
      flex: none;
    }
    .name {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
  `,
  host: { '[attr.title]': 'title()' },
})
export class ProviderBadge {
  readonly kind = input<ProviderKind>('github');
  /** Host da instância própria, mostrado na dica. */
  readonly host = input<string>();
  readonly name = input(true);
  readonly size = input(14);

  protected readonly github = computed(() => this.kind().startsWith('github'));
  protected readonly label = computed(() => PROVIDER_NAMES[this.kind()]);
  protected readonly title = computed(() => {
    const h = this.host();
    return h && h !== 'github.com' ? `${this.label()} · ${h}` : null;
  });
}
