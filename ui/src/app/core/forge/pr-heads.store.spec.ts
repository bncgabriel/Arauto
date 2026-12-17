import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import type { ForgeAccount } from '../ipc/bindings/ForgeAccount';
import type { ForgeRepo } from '../ipc/bindings/ForgeRepo';
import type { PrHead } from '../ipc/bindings/PrHead';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';
import { PrHeadsStore } from './pr-heads.store';

const forge: ForgeRepo = {
  host: 'github.com',
  owner: 'o',
  name: 'r',
  remote: 'origin',
  web_url: 'https://github.com/o/r',
};
const account: ForgeAccount = { host: 'github.com', login: 'ana' };
const head: PrHead = {
  number: 12,
  head_sha: 'a'.repeat(40),
  url: 'https://github.com/o/r/pull/12',
  draft: false,
  ci_state: 'success',
};

function setup(opts: { forge?: ForgeRepo; account?: ForgeAccount; fail?: boolean }) {
  const call = vi.fn(async () => {
    if (opts.fail) throw new Error('sem rede');
    return [head];
  });
  const repoStore = {
    repo: signal({ id: 7 }),
    forge: signal(opts.forge),
    account: signal(opts.account),
    graphVersion: signal(0),
    error: signal<string | undefined>(undefined),
  };
  TestBed.configureTestingModule({
    providers: [
      { provide: IpcService, useValue: { available: true, call } },
      { provide: RepoStore, useValue: repoStore },
    ],
  });
  const store = TestBed.inject(PrHeadsStore);
  return { store, call, repoStore };
}

async function settle(): Promise<void> {
  TestBed.tick();
  await new Promise((r) => setTimeout(r, 0));
  TestBed.tick();
}

describe('PrHeadsStore', () => {
  it('sem conta conectada: não chama o núcleo, não há selo nem erro', async () => {
    const { store, call, repoStore } = setup({ forge, account: undefined });
    store.attach();
    await settle();
    expect(call).not.toHaveBeenCalled();
    expect(store.bySha().size).toBe(0);
    expect(repoStore.error()).toBeUndefined();
  });

  it('sem remoto de forge: não chama o núcleo', async () => {
    const { store, call } = setup({ forge: undefined, account });
    store.attach();
    await settle();
    expect(call).not.toHaveBeenCalled();
  });

  it('com conta e grafo na tela: carrega o mapa por commit', async () => {
    const { store, call } = setup({ forge, account });
    store.attach();
    await settle();
    expect(call).toHaveBeenCalledWith('forge_pr_heads', { repo: 7 });
    expect(store.bySha().get(head.head_sha)).toEqual([head]);
  });

  it('sem grafo na tela não carrega', async () => {
    const { store, call } = setup({ forge, account });
    const detach = store.attach();
    detach();
    await settle();
    expect(call).not.toHaveBeenCalled();
  });

  it('erro do núcleo: mantém o mapa e não mostra erro', async () => {
    const { store, call, repoStore } = setup({ forge, account });
    store.attach();
    await settle();
    expect(store.bySha().size).toBe(1);
    call.mockRejectedValue(new Error('sem rede'));
    vi.useFakeTimers();
    try {
      repoStore.graphVersion.update((v) => v + 1);
      TestBed.tick();
      await vi.advanceTimersByTimeAsync(30_000);
    } finally {
      vi.useRealTimers();
    }
    expect(call).toHaveBeenCalledTimes(2);
    expect(store.bySha().size).toBe(1);
    expect(repoStore.error()).toBeUndefined();
  });

  it('janela escondida: adia, e ao voltar a ficar visível carrega', async () => {
    const { store, call, repoStore } = setup({ forge, account });
    store.attach();
    await settle();
    expect(call).toHaveBeenCalledTimes(1);
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    try {
      repoStore.graphVersion.update((v) => v + 1);
      TestBed.tick();
      await vi.advanceTimersByTimeAsync(60_000);
      expect(call).toHaveBeenCalledTimes(1);
      hidden.mockReturnValue(false);
      document.dispatchEvent(new Event('visibilitychange'));
      await vi.advanceTimersByTimeAsync(30_000);
    } finally {
      hidden.mockRestore();
      vi.useRealTimers();
    }
    expect(call).toHaveBeenCalledTimes(2);
  });

  it('não sobrepõe cargas: o que chega durante uma carga roda uma vez depois dela', async () => {
    const { store, call, repoStore } = setup({ forge, account });
    let release: (v: PrHead[]) => void = () => undefined;
    call.mockImplementation(() => new Promise<PrHead[]>((r) => (release = r)));
    vi.useFakeTimers();
    try {
      store.attach();
      TestBed.tick();
      await vi.advanceTimersByTimeAsync(1);
      expect(call).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(25_000);
      repoStore.graphVersion.update((v) => v + 1);
      TestBed.tick();
      await vi.advanceTimersByTimeAsync(25_000);
      expect(call).toHaveBeenCalledTimes(1);
      release([head]);
      await vi.advanceTimersByTimeAsync(25_000);
    } finally {
      vi.useRealTimers();
    }
    expect(call).toHaveBeenCalledTimes(2);
    expect(store.bySha().get(head.head_sha)).toEqual([head]);
  });
});
