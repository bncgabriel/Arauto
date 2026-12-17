import type { MergeMethod } from '../../core/ipc/bindings/MergeMethod';
import type { PullView } from '../../core/ipc/bindings/PullView';

export interface AutoMergeView {
  show: boolean;
  on: boolean;
  text: string;
}

const METHOD_TEXT: Record<MergeMethod, string> = {
  squash: 'squash',
  merge: 'merge commit',
  rebase: 'rebase',
};

const HIDDEN: AutoMergeView = { show: false, on: false, text: '' };

/**
 * O que mostrar do merge automático. Lê sempre o detalhe do PR (não a lista),
 * que é o que recarrega depois de ligar ou desligar.
 */
export function autoMergeView(
  d: Pick<PullView, 'pr' | 'mergeable_state'> | undefined,
  canAuto: boolean,
): AutoMergeView {
  if (!d || d.pr.state !== 'open') return HIDDEN;
  const on = d.pr.auto_merge;
  if (on) {
    const by = on.enabled_by ? ` por ${on.enabled_by}` : '';
    return {
      show: true,
      on: true,
      text: `Merge automático ligado${by} (${METHOD_TEXT[on.method]})`,
    };
  }
  // Pronto para merge: o GitHub recusa ligar; o botão de merge é a ação certa.
  const show = canAuto && !d.pr.draft && d.mergeable_state !== 'clean';
  return { show, on: false, text: '' };
}
