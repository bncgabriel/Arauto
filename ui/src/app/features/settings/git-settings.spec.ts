import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { IpcService } from '../../core/ipc/ipc.service';
import { RepoStore } from '../../core/repo/repo.store';
import { GitSettings } from './git-settings';

function setup(repo?: { id: number; name: string }) {
  const local: Record<string, string> = { 'user.name': 'Ana Local' };
  const calls: [string, unknown][] = [];
  const ipc = {
    available: true,
    on: () => Promise.resolve(() => undefined),
    call: (cmd: string, args: Record<string, unknown>) => {
      calls.push([cmd, args]);
      switch (cmd) {
        case 'git_setup':
          return Promise.resolve({ git_path: '/usr/bin/git', git_version: '2.43.0' });
        case 'ssh_public_keys':
          return Promise.resolve(['/home/a/.ssh/id_ed25519.pub']);
        case 'repo_config':
          return Promise.resolve([
            { key: 'user.name', value: local['user.name'], local: local['user.name'] },
            { key: 'user.email', value: 'ana@global.dev' },
          ]);
        case 'repo_config_set':
          if (args['value'] === null) delete local[args['key'] as string];
          else local[args['key'] as string] = args['value'] as string;
          return Promise.resolve();
      }
      return Promise.reject(new Error(cmd));
    },
  };
  TestBed.configureTestingModule({
    providers: [
      { provide: IpcService, useValue: ipc },
      { provide: RepoStore, useValue: { repo: signal(repo) } },
    ],
  });
  const fixture = TestBed.createComponent(GitSettings);
  return { fixture, calls, el: fixture.nativeElement as HTMLElement };
}

describe('GitSettings', () => {
  beforeEach(() => localStorage.clear());

  it('mostra o git encontrado e o LFS ausente', async () => {
    const { fixture, el } = setup();
    await fixture.whenStable();
    expect(el.textContent).toContain('/usr/bin/git · 2.43.0');
    expect(el.textContent).toContain('não instalado');
    expect(el.textContent).toContain('Abra um repositório');
  });

  it('grava o autor só no repositório e mostra o valor herdado', async () => {
    const { fixture, el, calls } = setup({ id: 7, name: 'arauto' });
    await fixture.whenStable();
    const name = el.querySelector<HTMLInputElement>('#user\\.name')!;
    const email = el.querySelector<HTMLInputElement>('#user\\.email')!;
    expect(name.value).toBe('Ana Local');
    expect(email.value).toBe('');
    expect(email.placeholder).toBe('ana@global.dev');
    expect(el.textContent).toContain('Vem da config global');

    name.value = '';
    name.dispatchEvent(new Event('change'));
    await fixture.whenStable();
    expect(calls).toContainEqual(['repo_config_set', { repo: 7, key: 'user.name', value: '' }]);
  });
});
