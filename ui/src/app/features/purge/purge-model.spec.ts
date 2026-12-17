import type { PurgePreview } from '../../core/ipc/bindings/PurgePreview';
import type { PurgeRef } from '../../core/ipc/bindings/PurgeRef';
import {
  BLOCKER_TEXT,
  canConfirm,
  canReview,
  canUntrack,
  canStart,
  pushTargets,
  refsSummary,
  STEPS,
} from './purge-model';

const preview = (over: Partial<PurgePreview> = {}): PurgePreview => ({
  path: '.env',
  paths: ['.env'],
  tracked: false,
  total_commits: 10,
  affected_commits: 4,
  signed_commits: 0,
  pushed_commits: 0,
  already_pushed: false,
  refs: [],
  stashes: 0,
  blockers: [],
  ...over,
});

const ref = (over: Partial<PurgeRef> = {}): PurgeRef => ({
  name: 'main',
  kind: 'branch',
  pushed: false,
  ...over,
});

describe('purge-model', () => {
  it('tem um texto em português para cada bloqueio', () => {
    for (const b of [
      'invalid_path',
      'path_not_in_history',
      'dirty_tree',
      'operation_in_progress',
      'detached_head',
      'shallow_clone',
      'confirmation_mismatch',
      'backup_diverged',
      'backup_not_found',
    ] as const) {
      expect(BLOCKER_TEXT[b].length).toBeGreaterThan(10);
    }
  });

  it('a primeira tela é a do segredo, antes de qualquer botão de reescrever', () => {
    expect(STEPS).toEqual(['secret', 'preview', 'confirm', 'done']);
  });

  it('só segue para a prévia com um caminho e só depois de a pessoa dizer que revogou o segredo', () => {
    expect(canReview('', false)).toBe(false);
    expect(canReview('  ', true)).toBe(false);
    expect(canReview('.env', false)).toBe(false);
    expect(canReview('.env', true)).toBe(true);
  });

  it('só começa com a prévia sem bloqueios e algo para reescrever', () => {
    expect(canStart(preview())).toBe(true);
    expect(canStart(preview({ blockers: ['dirty_tree'] }))).toBe(false);
    expect(canStart(preview({ affected_commits: 0 }))).toBe(false);
    expect(canStart(undefined)).toBe(false);
  });

  it('a confirmação digitada é exata, sem aparar espaços nem ignorar maiúsculas', () => {
    expect(canConfirm('.env', '.env')).toBe(true);
    expect(canConfirm('.env', '.ENV')).toBe(false);
    expect(canConfirm('.env', '.env ')).toBe(false);
    expect(canConfirm('.env', '')).toBe(false);
    expect(canConfirm('', '')).toBe(false);
  });

  it('o atalho de parar de rastrear só vale se o arquivo está rastreado e nada foi enviado', () => {
    expect(canUntrack(preview({ tracked: true }))).toBe(true);
    expect(canUntrack(preview({ tracked: true, already_pushed: true }))).toBe(false);
    expect(canUntrack(preview({ tracked: false }))).toBe(false);
    expect(canUntrack(preview({ tracked: true, blockers: ['dirty_tree'] }))).toBe(true);
  });

  it('resume as refs que mudam e quais já estavam no servidor', () => {
    expect(refsSummary([])).toBe('Nenhuma branch ou tag muda.');
    expect(refsSummary([ref(), ref({ name: 'dev', pushed: true, remote: 'origin/dev' })])).toBe(
      '2 branches mudam, 1 já enviada.',
    );
    expect(refsSummary([ref({ name: 'v1', kind: 'tag' })])).toBe('1 tag muda.');
    expect(
      refsSummary([ref(), ref({ name: 'v1', kind: 'tag' }), ref({ name: 'v2', kind: 'tag' })]),
    ).toBe('1 branch e 2 tags mudam.');
  });

  it('só oferece o envio das branches reescritas que já têm remoto', () => {
    const targets = pushTargets([
      ref({ name: 'main', pushed: true, remote: 'origin/main' }),
      ref({ name: 'local', pushed: false }),
      ref({ name: 'v1', kind: 'tag', pushed: false }),
      ref({ name: 'feat/x', pushed: true, remote: 'upstream/feat/x' }),
    ]);
    expect(targets).toEqual([
      { branch: 'main', remote: 'origin' },
      { branch: 'feat/x', remote: 'upstream' },
    ]);
  });
});
