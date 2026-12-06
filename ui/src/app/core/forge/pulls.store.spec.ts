import type { Check } from '../ipc/bindings/Check';
import type { PrReview } from '../ipc/bindings/PrReview';
import { checksSummary, latestReviews } from './pulls.store';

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
