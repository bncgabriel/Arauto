import { TestBed } from '@angular/core/testing';

import type { RefInfo } from '../ipc/bindings/RefInfo';
import type { RepoStatus } from '../ipc/bindings/RepoStatus';
import { BranchDrag } from './branch-drag';
import { RepoStore } from './repo.store';

function ref(name: string, kind: RefInfo['kind']): RefInfo {
  return {
    kind,
    name,
    full_name: name,
    target: 'abc',
    is_head: false,
    ahead: 0,
    behind: 0,
    upstream_gone: false,
  };
}

describe('BranchDrag', () => {
  it('aceita só branch local diferente da arrastada', () => {
    const store = TestBed.inject(RepoStore);
    const drag = TestBed.inject(BranchDrag);
    store.status.set({
      refs: [
        ref('main', 'local'),
        ref('feature/teste', 'local'),
        ref('origin/main', 'remote'),
        ref('v1.0', 'tag'),
      ],
    } as unknown as RepoStatus);

    expect(drag.accepts('main')).toBe(false); // nada sendo arrastado
    drag.dragging.set('feature/teste');
    expect(drag.accepts('main')).toBe(true);
    expect(drag.accepts('feature/teste')).toBe(false);
    expect(drag.accepts('origin/main')).toBe(false);
    expect(drag.accepts('v1.0')).toBe(false);
    expect(drag.isBranch('origin/main')).toBe(true);
    expect(drag.isBranch('v1.0')).toBe(false);
  });
});
