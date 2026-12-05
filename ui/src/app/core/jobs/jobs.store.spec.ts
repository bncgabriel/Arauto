import { TestBed } from '@angular/core/testing';

import { JobsStore } from './jobs.store';

describe('JobsStore', () => {
  it('acompanha o ciclo de vida de uma operação', () => {
    const store = TestBed.inject(JobsStore);
    store.apply({ type: 'queued', id: 1, repo: 'r', label: 'fetch', kind: 'write' });
    expect(store.active().map((j) => j.status)).toEqual(['queued']);

    store.apply({ type: 'started', id: 1 });
    store.apply({ type: 'progress', id: 1, message: 'Receiving objects: 40%', percent: 40 });
    expect(store.all()[0]).toMatchObject({ status: 'running', percent: 40 });

    store.apply({ type: 'failed', id: 1, error: { code: 'git_failed', message: 'falhou' } });
    expect(store.active()).toEqual([]);
    expect(store.all()[0].error?.code).toBe('git_failed');
  });

  it('ignora eventos de operação desconhecida', () => {
    const store = TestBed.inject(JobsStore);
    store.apply({ type: 'done', id: 99 });
    expect(store.all()).toEqual([]);
  });
});
