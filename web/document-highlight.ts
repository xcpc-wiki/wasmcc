import { StateEffect, type EditorSelection, type Text } from '@codemirror/state';
import { LSPPlugin } from '@codemirror/lsp-client';
import { Decoration, ViewPlugin, type DecorationSet, type EditorView, type ViewUpdate } from '@codemirror/view';

interface DocumentHighlight {
  range: {
    start: { line: number; character: number };
    end: { line: number; character: number };
  };
}

const setHighlights = StateEffect.define<{ generation: number; decorations: DecorationSet }>();
const highlight = Decoration.mark({ class: 'cm-selectionMatch' });

export const documentHighlights = ViewPlugin.fromClass(class {
  decorations: DecorationSet = Decoration.none;
  private readonly view: EditorView;
  private plugin: LSPPlugin | null;
  private generation = 0;
  private timer: number | undefined;
  private destroyed = false;

  constructor(view: EditorView) {
    this.view = view;
    this.plugin = LSPPlugin.get(view);
    this.schedule();
  }

  update(update: ViewUpdate) {
    const plugin = LSPPlugin.get(update.view);
    if (update.docChanged || update.selectionSet || update.focusChanged || plugin !== this.plugin) {
      this.clear();
      this.plugin = plugin;
      this.schedule();
    }
    for (const transaction of update.transactions) {
      for (const effect of transaction.effects) {
        if (effect.is(setHighlights) && effect.value.generation === this.generation) {
          this.decorations = effect.value.decorations;
        }
      }
    }
  }

  private clear() {
    this.generation++;
    clearTimeout(this.timer);
    this.timer = undefined;
    this.decorations = Decoration.none;
  }

  private schedule() {
    const selection = this.view.state.selection;
    if (!this.view.hasFocus || selection.ranges.length !== 1 || !selection.main.empty
      || !this.plugin?.client.serverCapabilities?.documentHighlightProvider) return;
    this.timer = window.setTimeout(() => {
      this.timer = undefined;
      void this.request();
    }, 120);
  }

  private current(generation: number, source: Text, selection: EditorSelection, plugin: LSPPlugin): boolean {
    return !this.destroyed && generation === this.generation && this.view.hasFocus
      && this.view.state.doc === source && this.view.state.selection.eq(selection)
      && this.view.plugin(documentHighlights) === this && LSPPlugin.get(this.view) === plugin
      && !!plugin.client.serverCapabilities?.documentHighlightProvider;
  }

  private async request() {
    const plugin = this.plugin;
    const { doc: source, selection } = this.view.state;
    const generation = this.generation;
    try {
      if (!plugin || !this.current(generation, source, selection, plugin)) return;
      plugin.client.sync();
      const result = await plugin.client.request<object, DocumentHighlight[] | null>('textDocument/documentHighlight', {
        textDocument: { uri: plugin.uri }, position: plugin.toPosition(selection.main.head, source),
      });
      // Old source/language coordinates may not even exist in the current text.
      // Check every identity before converting any part of the response.
      if (!this.current(generation, source, selection, plugin)) return;
      const decorations = Decoration.set((result ?? []).map(({ range }) => highlight.range(
        plugin.fromPosition(range.start, source), plugin.fromPosition(range.end, source),
      )), true);
      this.view.dispatch({ effects: setHighlights.of({ generation, decorations }) });
    } catch {
      // Every query starts with cleared marks. A failed or malformed reply must
      // leave them cleared, without leaking an unhandled promise rejection.
    }
  }

  destroy() {
    this.destroyed = true;
    this.clear();
  }
}, { decorations: plugin => plugin.decorations });
