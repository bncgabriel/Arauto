import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { HighlightStyle, bracketMatching, syntaxHighlighting } from '@codemirror/language';
import { EditorState, type Extension } from '@codemirror/state';
import {
  EditorView,
  drawSelection,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from '@codemirror/view';
import { tags as t } from '@lezer/highlight';

import { loadLanguage } from './cm-languages';
import type { EditorLanguage } from './editor-language';

export interface EditorHandlers {
  /** Texto novo a cada alteração. */
  change(text: string): void;
  save(): void;
}

const theme = EditorView.theme({
  '&': {
    height: '100%',
    color: 'var(--text)',
    backgroundColor: 'var(--surface)',
    fontSize: 'var(--code-size)',
  },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--font-mono)', lineHeight: '1.55' },
  '.cm-content': { caretColor: 'var(--text)' },
  '.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--text)' },
  '.cm-gutters': {
    color: 'var(--text-faint)',
    backgroundColor: 'var(--surface)',
    borderRight: '1px solid var(--row-border)',
  },
  '.cm-activeLine': { backgroundColor: 'var(--surface-hover)' },
  '.cm-activeLineGutter': { backgroundColor: 'var(--surface-hover)', color: 'var(--text-muted)' },
  '.cm-selectionBackground, &.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground':
    { backgroundColor: 'var(--selection-pill)' },
  '.cm-matchingBracket': { backgroundColor: 'var(--selection-strong)', outline: 'none' },
});

const highlight = HighlightStyle.define([
  { tag: [t.keyword, t.modifier, t.operatorKeyword], color: 'var(--violet)' },
  { tag: [t.string, t.special(t.string), t.regexp], color: 'var(--success)' },
  { tag: [t.number, t.bool, t.null, t.atom], color: 'var(--warning)' },
  {
    tag: [t.comment, t.lineComment, t.blockComment],
    color: 'var(--text-faint)',
    fontStyle: 'italic',
  },
  {
    tag: [t.function(t.variableName), t.function(t.propertyName), t.labelName],
    color: 'var(--accent-text)',
  },
  { tag: [t.typeName, t.className, t.namespace], color: 'var(--lane-5)' },
  { tag: [t.propertyName, t.attributeName], color: 'var(--accent-soft)' },
  { tag: [t.tagName, t.heading], color: 'var(--danger)' },
  { tag: [t.meta, t.processingInstruction], color: 'var(--text-muted)' },
  { tag: t.link, color: 'var(--accent-text)', textDecoration: 'underline' },
  { tag: t.strong, fontWeight: '600' },
  { tag: t.emphasis, fontStyle: 'italic' },
]);

/** Cria o editor em `parent`, com a linguagem do arquivo e Ctrl/Cmd+S ligado a `handlers.save`. */
export async function createEditor(
  parent: HTMLElement,
  doc: string,
  language: EditorLanguage | undefined,
  handlers: EditorHandlers,
): Promise<EditorView> {
  const lang = language ? await loadLanguage(language).catch(() => undefined) : undefined;
  const extensions: Extension[] = [
    lineNumbers(),
    highlightActiveLine(),
    highlightActiveLineGutter(),
    drawSelection(),
    history(),
    bracketMatching(),
    syntaxHighlighting(highlight),
    theme,
    keymap.of([
      {
        key: 'Mod-s',
        preventDefault: true,
        run: () => {
          handlers.save();
          return true;
        },
      },
      indentWithTab,
      ...defaultKeymap,
      ...historyKeymap,
    ]),
    EditorView.updateListener.of((u) => {
      if (u.docChanged) handlers.change(u.state.doc.toString());
    }),
    ...(lang ? [lang] : []),
  ];
  return new EditorView({ state: EditorState.create({ doc, extensions }), parent });
}
