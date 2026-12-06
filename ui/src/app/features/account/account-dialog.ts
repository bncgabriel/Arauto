import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  signal,
} from '@angular/core';
import { openUrl } from '@tauri-apps/plugin-opener';

import { AccountsStore, GITHUB_HOST } from '../../core/forge/accounts.store';
import type { DeviceCode } from '../../core/ipc/bindings/DeviceCode';
import { IpcError, IpcService } from '../../core/ipc/ipc.service';
import { ProviderBadge } from '../../core/ui/provider';

type Method = 'browser' | 'token';

/** "Adicionar conta": GitHub pelo navegador (código) ou com token pessoal. */
@Component({
  selector: 'app-account-dialog',
  templateUrl: './account-dialog.html',
  styleUrl: './account-dialog.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
  host: { '(document:keydown.escape)': 'cancel()' },
})
export class AccountDialog {
  private readonly ipc = inject(IpcService);
  protected readonly accounts = inject(AccountsStore);

  /** github.com ou uma instância própria (Self-Hosted ou Dedicated). */
  protected readonly hosting = signal<'cloud' | 'server'>(
    (this.accounts.request()?.host ?? GITHUB_HOST) === GITHUB_HOST ? 'cloud' : 'server',
  );
  protected readonly serverUrl = signal(
    this.hosting() === 'server' ? `https://${this.accounts.request()?.host}` : '',
  );
  protected readonly method = signal<Method>(this.accounts.browserLogin() ? 'browser' : 'token');
  protected readonly token = signal('');

  protected readonly code = signal<DeviceCode | undefined>(undefined);
  protected readonly waiting = signal(false);
  protected readonly copied = signal(false);
  protected readonly error = signal<string | undefined>(undefined);
  /** Segundos restantes do código. */
  protected readonly remaining = signal(0);
  private timer: ReturnType<typeof setInterval> | undefined;

  /** Host escolhido (sem https://). */
  protected readonly host = computed(() => {
    if (this.hosting() === 'cloud') return GITHUB_HOST;
    const raw = this.serverUrl().trim();
    try {
      return new URL(raw.includes('://') ? raw : `https://${raw}`).host;
    } catch {
      return '';
    }
  });

  /** O navegador só funciona no github.com, onde o app está registrado. */
  protected readonly browserAvailable = computed(
    () => this.accounts.browserLogin() && this.hosting() === 'cloud',
  );

  protected readonly tokenUrl = computed(() =>
    this.host()
      ? `https://${this.host()}/settings/tokens/new?scopes=repo,read:org&description=Arauto`
      : '',
  );

  constructor() {
    inject(DestroyRef).onDestroy(() => {
      clearInterval(this.timer);
      if (this.waiting()) void this.ipc.call('forge_device_cancel');
    });
  }

  protected setHosting(h: 'cloud' | 'server'): void {
    this.hosting.set(h);
    if (h === 'server') this.method.set('token');
    this.reset();
  }

  protected setMethod(m: Method): void {
    this.method.set(m);
    this.reset();
  }

  private reset(): void {
    if (this.waiting()) void this.ipc.call('forge_device_cancel');
    clearInterval(this.timer);
    this.code.set(undefined);
    this.waiting.set(false);
    this.error.set(undefined);
  }

  /** Pede o código, abre o navegador e espera a confirmação. */
  protected async startBrowser(): Promise<void> {
    this.reset();
    try {
      const code = await this.ipc.call('forge_device_start');
      this.code.set(code);
      this.remaining.set(code.expires_in);
      this.timer = setInterval(() => this.remaining.update((s) => Math.max(0, s - 1)), 1000);
      await this.copy();
      this.openBrowser();
      this.waiting.set(true);
      const account = await this.ipc.call('forge_device_wait');
      this.waiting.set(false);
      this.accounts.request()?.finish(account);
    } catch (e) {
      this.waiting.set(false);
      clearInterval(this.timer);
      if (e instanceof IpcError && e.error.code === 'cancelled') return;
      this.code.set(undefined);
      this.error.set(e instanceof IpcError ? e.message : String(e));
    }
  }

  protected openBrowser(): void {
    const uri = this.code()?.verification_uri;
    if (uri?.startsWith('https://')) void openUrl(uri);
  }

  protected async copy(): Promise<void> {
    const c = this.code()?.user_code;
    if (!c) return;
    try {
      await navigator.clipboard.writeText(c);
      this.copied.set(true);
      setTimeout(() => this.copied.set(false), 1500);
    } catch {
      // Sem área de transferência: a pessoa digita o código.
    }
  }

  protected openTokenPage(): void {
    const url = this.tokenUrl();
    if (url) void openUrl(url);
  }

  protected async connectToken(): Promise<void> {
    const host = this.host();
    if (!host || !this.token().trim()) return;
    this.error.set(undefined);
    try {
      const account = await this.accounts.loginWithToken(host, this.token());
      this.accounts.request()?.finish(account);
    } catch (e) {
      this.error.set(e instanceof IpcError ? e.message : String(e));
    }
  }

  protected cancel(): void {
    this.reset();
    this.accounts.request()?.finish(undefined);
  }

  protected minutes(): number {
    return Math.max(1, Math.ceil(this.remaining() / 60));
  }
}
