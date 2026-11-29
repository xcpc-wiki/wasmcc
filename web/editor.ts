import { basicSetup, EditorView } from 'codemirror';
import { EditorState, Prec, Compartment } from '@codemirror/state';
import { keymap, runScopeHandlers } from '@codemirror/view';
import { indentWithTab } from '@codemirror/commands';
import { cpp } from '@codemirror/lang-cpp';
import { closeLintPanel } from '@codemirror/lint';
import { indentUnit } from '@codemirror/language';
import { jumpToDefinitionKeymap } from '@codemirror/lsp-client';
import { catppuccinLatte } from '@catppuccin/codemirror';
import { attachLanguageServer } from './lsp.ts';
import type { Diagnostic, Language } from './types.ts';
import { editorPhrases, type Locale } from './locale.ts';
import { errorLens } from './error-lens.ts';

interface EditorOptions {
  parent: HTMLElement;
  source: string;
  language: Language;
  locale: Locale;
  onChange: (source: string) => void;
}
export interface CodeEditor {
  readonly source: string;
  configure(language: Language, locale: Locale): void;
  replace(source: string): void;
  focusDiagnostic(diagnostic: Diagnostic): void;
  destroy(): void;
}

export function createEditor({ parent, source, language, locale, onChange }: EditorOptions): CodeEditor {
  const phrases = new Compartment();
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: source,
      extensions: [
        basicSetup, cpp(), indentUnit.of('  '),
        catppuccinLatte,
        EditorView.editorAttributes.of(view =>
          view.state.selection.ranges.some(range => !range.empty) ? { class: 'cm-has-selection' } : null),
        EditorView.theme({
          '.cm-scroller': { fontFamily: 'var(--font-mono)' },
          '.cm-gutters.cm-gutters-before': { borderInlineEnd: '1px solid var(--color-border)' },
          '.cm-lineNumbers .cm-gutterElement': { paddingLeft: '8px', minWidth: 'calc(4ch + 11px)' },
          '.cm-foldGutter': { minWidth: '1em' },
          '.cm-line.cm-activeLine:not(.cm-errorLine), .cm-gutters .cm-activeLineGutter': {
            backgroundColor: 'var(--color-surface)',
          },
          // CodeMirror paints selection behind the text; Latte's opaque line
          // highlight would otherwise cover the selection on the active line.
          '&.cm-has-selection .cm-activeLine:not(.cm-errorLine)': {
            backgroundColor: 'transparent',
          },
          '.cm-completionDetail': { fontStyle: 'normal', opacity: '0.65' },
          '.cm-tooltip-lint': { fontFamily: 'var(--font-mono)' },
        }),
        errorLens,
        keymap.of(jumpToDefinitionKeymap),
        phrases.of(EditorState.phrases.of(editorPhrases[locale])),
        EditorView.contentAttributes.of({ spellcheck: 'false' }),
        Prec.highest(keymap.of([indentWithTab])),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) onChange(update.state.doc.toString());
        }),
      ],
    }),
  });
  const analysis = attachLanguageServer(view, language, locale);
  function position(diagnostic: Diagnostic) {
    const line = view.state.doc.line(Math.min(diagnostic.line ?? 1, view.state.doc.lines));
    return line.from + [...line.text].slice(0, Math.max(0, (diagnostic.column ?? 1) - 1)).join('').length;
  }
  return {
    get source() { return view.state.doc.toString(); },
    configure(nextLanguage: Language, nextLocale: Locale) {
      if (locale === nextLocale && language === nextLanguage) return;
      if (locale !== nextLocale) {
        // These built-in panels capture their labels at construction.
        runScopeHandlers(view, new KeyboardEvent('keydown', { key: 'Escape' }), 'search-panel');
        closeLintPanel(view);
        view.dispatch({ effects: phrases.reconfigure(EditorState.phrases.of(editorPhrases[nextLocale])) });
      }
      language = nextLanguage; locale = nextLocale;
      analysis.configure(language, locale);
    },
    replace(source: string) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: source }, selection: { anchor: 0 } });
      view.scrollDOM.scrollTop = 0;
    },
    focusDiagnostic(d: Diagnostic) {
      const from = position(d);
      view.dispatch({ selection: { anchor: from }, effects: EditorView.scrollIntoView(from, { y: 'center' }) });
      view.focus();
    },
    destroy() { analysis.destroy(); view.destroy(); },
  };
}
