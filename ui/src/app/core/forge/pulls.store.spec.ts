import { TestBed } from '@angular/core/testing';

import type { Check } from '../ipc/bindings/Check';
import type { PrReview } from '../ipc/bindings/PrReview';
import { IpcService } from '../ipc/ipc.service';
import { RepoStore } from '../repo/repo.store';
import {
  PullsStore,
  checksSummary,
  draftKey,
  latestReviews,
  removeDraft,
  upsertDraft,
  type ReviewDraft,
} from './pulls.store';

const check = (status: string, conclusion?: string): Check => ({ name: 'x', status, conclusion });
const review = (author: string, state: string): PrReview => ({ author, state, body: '' });

describe('checks e revisões de PR', () => {
  it('resume os checks', () => {
    expect(checksSummary([]).state).toBe('none');
    expect(checksSummary([check('completed', 'success'), check('completed', 'skipped')])).toEqual({
      state: 'success',
      passed: 2,
      total: 2,
    });
    expect(
      checksSummary([check('completed', 'success'), check('completed', 'failure')]).state,
    ).toBe('failure');
    expect(checksSummary([check('in_progress'), check('completed', 'failure')]).state).toBe(
      'pending',
    );
  });

  it('vale a última revisão de cada pessoa, sem os comentários', () => {
    const out = latestReviews([
      review('ana', 'CHANGES_REQUESTED'),
      review('ana', 'COMMENTED'),
      review('ana', 'APPROVED'),
      review('bia', 'COMMENTED'),
    ]);
    expect(out).toEqual([review('ana', 'APPROVED')]);
  });
});

describe('revisão com comentários na linha', () => {
  let calls: { cmd: string; args: Record<string, unknown> }[];
  let failing: boolean;

  beforeEach(() => {
    calls = [];
    failing = false;
    const ipc = {
      call: async (cmd: string, args: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === 'forge_pull_review_submit' && failing) throw new Error('422');
        return [];
      },
    };
    const repo = {
      repo: () => ({ id: 7 }),
      forge: () => ({ remote: 'origin' }),
      account: () => ({ login: 'ana' }),
      view: () => 'pulls',
      run: async (fn: () => Promise<unknown>) => {
        try {
          return await fn();
        } catch {
          return undefined;
        }
      },
    };
    TestBed.configureTestingModule({
      providers: [
        { provide: IpcService, useValue: ipc },
        { provide: RepoStore, useValue: repo },
      ],
    });
  });

  const draft = (line: number, body = 'x') => ({
    path: 'a.rs',
    line,
    side: 'right' as const,
    body,
  });

  it('cada PR tem os seus rascunhos, e uma linha tem um só', () => {
    const store = TestBed.inject(PullsStore);
    store.addDraft(1, draft(3, 'um'));
    store.addDraft(1, draft(3, 'editado'));
    store.addDraft(1, draft(4));
    store.addDraft(2, draft(3));
    expect(store.draftsOf(1)).toEqual([draft(3, 'editado'), draft(4)]);
    expect(store.draftsOf(2)).toEqual([draft(3)]);
    store.removeDraft(1, draft(3));
    expect(store.draftsOf(1)).toEqual([draft(4)]);
  });

  it('envia todos os rascunhos do PR numa chamada só e depois os limpa', async () => {
    const store = TestBed.inject(PullsStore);
    store.addDraft(5, draft(3));
    store.addDraft(5, draft(8));
    store.addDraft(6, draft(1));
    const ok = await store.submitReview(5, 'abc', 'comment', 'texto');
    expect(ok).toBe(true);
    const sent = calls.filter((c) => c.cmd === 'forge_pull_review_submit');
    expect(sent).toHaveLength(1);
    expect(sent[0].args).toEqual({
      repo: 7,
      number: 5,
      review: {
        head_sha: 'abc',
        event: 'comment',
        body: 'texto',
        comments: [draft(3), draft(8)],
      },
    });
    expect(store.draftsOf(5)).toEqual([]);
    expect(store.draftsOf(6)).toEqual([draft(1)]);
  });

  it('se o envio falha, os rascunhos continuam', async () => {
    const store = TestBed.inject(PullsStore);
    store.addDraft(5, draft(3));
    failing = true;
    expect(await store.submitReview(5, 'abc', 'approve', '')).toBe(false);
    expect(store.draftsOf(5)).toEqual([draft(3)]);
  });

  it('responder e resolver chamam os comandos certos', async () => {
    const store = TestBed.inject(PullsStore);
    await store.reply(5, 99, 'feito');
    await store.resolve('PRRT_1', true);
    expect(calls.find((c) => c.cmd === 'forge_pull_reply')?.args).toEqual({
      repo: 7,
      number: 5,
      commentId: 99,
      body: 'feito',
    });
    expect(calls.find((c) => c.cmd === 'forge_pull_resolve')?.args).toEqual({
      repo: 7,
      threadId: 'PRRT_1',
      resolved: true,
    });
  });
});

const draftOf = (extra: Partial<ReviewDraft> = {}): ReviewDraft => ({
  path: 'src/a.rs',
  line: 2,
  side: 'right',
  body: 'oi',
  ...extra,
});

describe('rascunhos', () => {
  it('a chave é caminho + lado + linha', () => {
    expect(draftKey(draftOf())).toBe(draftKey(draftOf({ body: 'outro' })));
    expect(draftKey(draftOf())).not.toBe(draftKey(draftOf({ side: 'left' })));
    expect(draftKey(draftOf())).not.toBe(draftKey(draftOf({ line: 3 })));
  });

  it('adicionar na mesma linha edita o que já existe', () => {
    const one = upsertDraft([], draftOf());
    const two = upsertDraft(one, draftOf({ body: 'editado' }));
    expect(two).toEqual([draftOf({ body: 'editado' })]);
    expect(upsertDraft(two, draftOf({ line: 5 }))).toHaveLength(2);
    expect(one).toEqual([draftOf()]);
  });

  it('remove só o da linha pedida', () => {
    const list = [draftOf(), draftOf({ line: 5 })];
    expect(removeDraft(list, draftKey(draftOf()))).toEqual([draftOf({ line: 5 })]);
  });
});
