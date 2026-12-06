import { ChangeDetectionStrategy, Component, inject, input, output } from '@angular/core';

import { AccountsStore } from '../../core/forge/accounts.store';
import type { AppInfo } from '../../core/ipc/bindings/AppInfo';
import { RepoStore } from '../../core/repo/repo.store';
import { SettingsStore } from '../../core/settings/settings.store';
import { laneFor, relativeDay, shortPath } from '../../core/ui/format';
import { ProviderBadge } from '../../core/ui/provider';

/** Tela inicial: abrir, clonar, criar, recentes e contas. */
@Component({
  selector: 'app-home',
  templateUrl: './home.html',
  styleUrl: './home.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  imports: [ProviderBadge],
})
export class Home {
  protected readonly store = inject(RepoStore);
  protected readonly settings = inject(SettingsStore);
  protected readonly accounts = inject(AccountsStore);

  readonly info = input<AppInfo>();
  readonly openRepo = output();
  readonly cloneRepo = output();
  readonly initRepo = output();

  protected readonly lane = laneFor;
  protected readonly when = relativeDay;
  protected readonly short = shortPath;

  protected setReopen(on: boolean): void {
    this.settings.update({ reopenTabs: on });
  }
}
