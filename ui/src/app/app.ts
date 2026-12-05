import { ChangeDetectionStrategy, Component, inject, resource } from '@angular/core';

import { IpcService } from './core/ipc/ipc.service';

@Component({
  selector: 'app-root',
  templateUrl: './app.html',
  styleUrl: './app.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class App {
  private readonly ipc = inject(IpcService);
  protected readonly inTauri = this.ipc.available;
  protected readonly info = resource({
    loader: () => (this.inTauri ? this.ipc.call('app_info') : Promise.resolve(undefined)),
  });
}
