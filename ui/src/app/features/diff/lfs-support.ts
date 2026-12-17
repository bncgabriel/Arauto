import { Injectable, inject, resource } from '@angular/core';

import { IpcService } from '../../core/ipc/ipc.service';

/** Se o Git LFS está instalado; consulta uma vez por sessão (`git lfs version` abre um processo). */
@Injectable({ providedIn: 'root' })
export class LfsSupport {
  private readonly ipc = inject(IpcService);
  private readonly setup = resource({
    loader: async () => {
      try {
        return !!(await this.ipc.call('git_setup')).lfs_version;
      } catch {
        return false;
      }
    },
  });
  readonly installed = () => (this.setup.hasValue() ? this.setup.value() : false);
}
