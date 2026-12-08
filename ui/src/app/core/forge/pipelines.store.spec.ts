import { averageDuration, duration, elapsed, stageOf, stages, stateOf } from './pipelines.store';
import type { PipelineJob } from '../ipc/bindings/PipelineJob';
import type { PipelineRun } from '../ipc/bindings/PipelineRun';

function job(id: number, name: string): PipelineJob {
  return { id, name, status: 'completed', conclusion: 'success', url: '', steps: [] };
}

function run(id: number, over: Partial<PipelineRun> = {}): PipelineRun {
  return {
    id,
    number: id,
    workflow: 'CI',
    title: 't',
    sha: 'abc',
    event: 'push',
    status: 'completed',
    conclusion: 'success',
    actor: 'ana',
    created_at: '2026-12-07T10:00:00Z',
    updated_at: '2026-12-07T10:05:00Z',
    started_at: '2026-12-07T10:00:00Z',
    url: '',
    ...over,
  };
}

describe('pipelines', () => {
  it('formata durações', () => {
    expect(duration(48)).toBe('48s');
    expect(duration(192)).toBe('3m12s');
    expect(duration(3900)).toBe('1h05m');
  });

  it('mede o tempo entre datas', () => {
    expect(elapsed('2026-12-07T10:00:00Z', '2026-12-07T10:01:30Z')).toBe(90);
    expect(elapsed(undefined)).toBe(0);
  });

  it('classifica a situação', () => {
    expect(stateOf({ status: 'in_progress' })).toBe('running');
    expect(stateOf({ status: 'queued' })).toBe('queued');
    expect(stateOf({ status: 'completed', conclusion: 'timed_out' })).toBe('failure');
    expect(stateOf({ status: 'completed', conclusion: 'cancelled' })).toBe('cancelled');
  });

  it('agrupa jobs por etapa', () => {
    expect(stageOf('build (linux)')).toBe('build');
    expect(stageOf('test / unit')).toBe('test');
    const out = stages([job(1, 'build (linux)'), job(2, 'lint'), job(3, 'build (windows)')]);
    expect(out.map((s) => [s.name, s.jobs.length])).toEqual([
      ['build', 2],
      ['lint', 1],
    ]);
  });

  it('calcula a média só das execuções que passaram', () => {
    const runs = [
      run(1),
      run(2, { updated_at: '2026-12-07T10:03:00Z' }),
      run(3, { conclusion: 'failure', updated_at: '2026-12-07T11:00:00Z' }),
      run(4, { workflow: 'Outro' }),
    ];
    expect(averageDuration(runs, 'CI')).toBe(240);
    expect(averageDuration(runs, 'Nenhum')).toBeUndefined();
  });
});
