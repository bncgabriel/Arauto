import type { MergePreview } from '../ipc/bindings/MergePreview';
import type { RefInfo } from '../ipc/bindings/RefInfo';
import { previewMessage, remoteChecks, warningFiles } from './merge-preview';

const preview = (p: Partial<MergePreview>): MergePreview => ({
  clean: false,
  conflicts: [],
  unknown: false,
  ...p,
});

function local(name: string, o: Partial<RefInfo> = {}): RefInfo {
  return {
    kind: 'local',
    name,
    full_name: `refs/heads/${name}`,
    target: `${name}-local`,
    is_head: false,
    upstream: `origin/${name}`,
    ahead: 1,
    behind: 1,
    upstream_gone: false,
    ...o,
  };
}

function remote(name: string, target = `${name}-remote`): RefInfo {
  return {
    kind: 'remote',
    name,
    full_name: `refs/remotes/${name}`,
    target,
    is_head: false,
    ahead: 0,
    behind: 0,
    upstream_gone: false,
  };
}

describe('previewMessage', () => {
  it('não diz nada sem resposta ou com git antigo (unknown)', () => {
    expect(previewMessage(undefined)).toBe('');
    expect(previewMessage(preview({ unknown: true }))).toBe('');
  });

  it('diz que não há conflitos', () => {
    expect(previewMessage(preview({ clean: true }))).toBe('Sem conflitos.');
  });

  it('lista os arquivos que vão conflitar', () => {
    expect(previewMessage(preview({ conflicts: ['a.txt', 'src/b.ts'] }))).toBe(
      'Vai conflitar em: a.txt, src/b.ts',
    );
  });

  it('resume quando são muitos arquivos', () => {
    const files = ['1', '2', '3', '4', '5', '6', '7'];
    expect(previewMessage(preview({ conflicts: files }))).toBe(
      'Vai conflitar em: 1, 2, 3, 4, 5 e mais 2',
    );
  });
});

describe('remoteChecks', () => {
  it('confere só branch local divergida, com upstream que existe na lista', () => {
    const refs = [
      local('main'),
      local('so-ahead', { behind: 0 }),
      local('so-behind', { ahead: 0 }),
      local('sem-upstream', { upstream: undefined }),
      local('apagada', { upstream_gone: true }),
      local('fantasma'),
      remote('origin/main'),
      remote('origin/so-ahead'),
      remote('origin/so-behind'),
      remote('origin/sem-upstream'),
      remote('origin/apagada'),
    ];
    expect(remoteChecks(refs).map((c) => [c.branch, c.upstream])).toEqual([
      ['main', 'origin/main'],
    ]);
  });

  it('a chave muda quando o commit local ou o remoto muda', () => {
    const base = remoteChecks([local('main'), remote('origin/main', 'r1')])[0];
    const moveLocal = remoteChecks([
      local('main', { target: 'novo' }),
      remote('origin/main', 'r1'),
    ])[0];
    const moveRemote = remoteChecks([local('main'), remote('origin/main', 'r2')])[0];
    const same = remoteChecks([local('main'), remote('origin/main', 'r1')])[0];
    expect(same.key).toBe(base.key);
    expect(moveLocal.key).not.toBe(base.key);
    expect(moveRemote.key).not.toBe(base.key);
  });
});

describe('warningFiles', () => {
  it('só avisa com conflito confirmado', () => {
    expect(warningFiles(undefined)).toEqual([]);
    expect(warningFiles(preview({ unknown: true }))).toEqual([]);
    expect(warningFiles(preview({ clean: true }))).toEqual([]);
    expect(warningFiles(preview({ conflicts: ['a.txt'] }))).toEqual(['a.txt']);
  });
});
