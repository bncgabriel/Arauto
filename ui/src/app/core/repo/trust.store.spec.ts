import { TestBed } from '@angular/core/testing';

import type { RepoSummary } from '../ipc/bindings/RepoSummary';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from './repo.store';
import { TrustStore } from './trust.store';

const aberto = (trusted: boolean): RepoSummary => ({
  id: 7,
  path: '/home/ana/arauto',
  name: 'arauto',
  total_commits: 3,
  max_width: 1,
  trusted,
});

describe('TrustStore', () => {
  function setup(opts: { trustedAfter: boolean }) {
    const calls: [string, Record<string, unknown> | undefined][] = [];
    let list = ['/home/ana/arauto'];
    TestBed.configureTestingModule({
      providers: [
        {
          provide: IpcService,
          useValue: {
            available: false,
            on: () => Promise.resolve(() => undefined),
            call: (cmd: string, args?: Record<string, unknown>) => {
              calls.push([cmd, args]);
              if (cmd === 'trusted_repos') return Promise.resolve(list);
              if (cmd === 'untrust_repo') list = [];
              if (cmd === 'is_trusted') return Promise.resolve(opts.trustedAfter);
              return Promise.resolve(undefined);
            },
          },
        },
      ],
    });
    const repos = TestBed.inject(RepoStore);
    const trust = TestBed.inject(TrustStore);
    return { repos, trust, calls };
  }

  it('lê a lista do núcleo', async () => {
    const { trust } = setup({ trustedAfter: true });
    await trust.load();
    expect(trust.list()).toEqual(['/home/ana/arauto']);
  });

  it('confiar grava e relê só o estado de confiança do repositório aberto', async () => {
    const { repos, trust, calls } = setup({ trustedAfter: true });
    repos.repo.set(aberto(false));
    expect(trust.restricted()).toBe(true);
    await trust.trust('/home/ana/arauto');
    expect(calls.map((c) => c[0])).toEqual(['trust_repo', 'is_trusted', 'trusted_repos']);
    expect(calls[0][1]).toEqual({ path: '/home/ana/arauto' });
    expect(repos.repo()?.trusted).toBe(true);
    expect(trust.restricted()).toBe(false);
  });

  it('remover tira da lista e volta ao modo restrito', async () => {
    const { repos, trust, calls } = setup({ trustedAfter: false });
    repos.repo.set(aberto(true));
    await trust.load();
    await trust.untrust('/home/ana/arauto');
    expect(calls.some((c) => c[0] === 'untrust_repo')).toBe(true);
    expect(trust.list()).toEqual([]);
    expect(repos.repo()?.trusted).toBe(false);
    expect(trust.restricted()).toBe(true);
  });

  it('o estado do repositório aberto vem do núcleo, não da comparação de textos', async () => {
    const { repos, trust, calls } = setup({ trustedAfter: false });
    // Aberto por um atalho: o caminho da lista é o canônico, outro texto.
    repos.repo.set({ ...aberto(true), path: '/atalho/arauto' });
    await trust.untrust('/home/ana/arauto');
    expect(calls).toContainEqual(['is_trusted', { path: '/atalho/arauto' }]);
    expect(repos.repo()?.trusted).toBe(false);
  });
});
