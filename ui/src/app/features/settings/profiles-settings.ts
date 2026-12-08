import { ChangeDetectionStrategy, Component, computed, inject, resource } from '@angular/core';

import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { type Profile, newProfile } from '../../core/settings/profiles';
import { SettingsStore } from '../../core/settings/settings.store';
import { DialogService } from '../../core/ui/dialog.service';
import { shortPath } from '../../core/ui/format';

/** Seção "Perfis": identidade e assinatura que trocam conforme a pasta do repositório. */
@Component({
  selector: 'app-profiles-settings',
  templateUrl: './profiles-settings.html',
  styleUrl: './settings-page.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfilesSettings {
  private readonly ipc = inject(IpcService);
  private readonly dialogs = inject(DialogService);
  private readonly store = inject(RepoStore);
  protected readonly settings = inject(SettingsStore);
  protected readonly shortPath = shortPath;

  protected readonly profiles = computed(() => this.settings.value().profiles);

  /** Perfil em uso no repositório aberto. */
  protected readonly active = computed(() => this.settings.profileFor(this.store.repo()?.path));

  protected readonly sshKeys = resource({
    loader: () => (this.ipc.available ? this.ipc.call('ssh_public_keys', {}) : Promise.resolve([])),
  });

  protected add(): void {
    const p = newProfile(this.profiles().length ? 'Novo perfil' : 'Trabalho');
    const repo = this.store.repo()?.path;
    // Primeiro perfil: já sugere a pasta do repositório aberto.
    if (repo && !this.profiles().length) {
      p.folders = shortPath(repo).replace(/\/[^/]+$/, '') + '/**';
    }
    this.settings.update({ profiles: [...this.profiles(), p] });
  }

  protected duplicate(p: Profile): void {
    const copy = { ...p, id: crypto.randomUUID(), name: `${p.name} (cópia)`, folders: '' };
    this.settings.update({ profiles: [...this.profiles(), copy] });
  }

  protected async remove(p: Profile): Promise<void> {
    const ok = await this.dialogs.confirm(
      `Apagar o perfil ${p.name}?`,
      'Os repositórios das pastas dele voltam a usar a config do git.',
      'Apagar',
      true,
    );
    if (ok) this.settings.update({ profiles: this.profiles().filter((x) => x.id !== p.id) });
  }

  protected set(p: Profile, change: Partial<Profile>): void {
    this.settings.update({
      profiles: this.profiles().map((x) => (x.id === p.id ? { ...x, ...change } : x)),
    });
  }

  protected move(p: Profile, delta: number): void {
    const list = [...this.profiles()];
    const i = list.findIndex((x) => x.id === p.id);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= list.length) return;
    [list[i], list[j]] = [list[j], list[i]];
    this.settings.update({ profiles: list });
  }

  protected text(event: Event): string {
    return (event.target as HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement).value;
  }
}
