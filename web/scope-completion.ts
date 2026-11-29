import {
  autocompletion, closeCompletion, currentCompletions, insertCompletionText, pickedCompletion,
  type CompletionContext, type CompletionResult, type CompletionSource,
} from '@codemirror/autocomplete';
import { LSPPlugin, serverCompletionSource } from '@codemirror/lsp-client';
import { ViewPlugin, type EditorView, type ViewUpdate } from '@codemirror/view';

export function scopeCompletion(enabled: () => boolean) {
  const lifetime = ViewPlugin.fromClass(class {
    private plugin: LSPPlugin | null;
    private generation = 0;
    private request = 0;
    private destroyed = false;
    readonly view: EditorView;

    constructor(view: EditorView) {
      this.view = view;
      this.plugin = LSPPlugin.get(view);
    }

    update(update: ViewUpdate) {
      const plugin = LSPPlugin.get(update.view);
      const replaced = plugin !== this.plugin;
      if (update.docChanged || update.selectionSet || replaced) this.generation++;
      this.plugin = plugin;
      if (replaced) this.queueClose();
    }

    begin(context: CompletionContext): () => boolean {
      const plugin = LSPPlugin.get(this.view);
      const generation = this.generation;
      const request = ++this.request;
      const { doc, selection } = context.state;
      // Incomplete scope results must be requested again after any edit.
      context.addEventListener('abort', () => {
        if (request === this.request) this.request++;
      }, { onDocChange: true });
      return () => !this.destroyed && enabled() && !context.aborted
        && generation === this.generation && request === this.request
        && this.view.plugin(lifetime) === this && LSPPlugin.get(this.view) === plugin
        && !!plugin?.client.serverCapabilities?.completionProvider
        && this.view.state.doc === doc && this.view.state.selection.eq(selection)
        && selection.ranges.length === 1 && selection.main.empty && selection.main.head === context.pos;
    }

    queueClose() {
      const generation = this.generation;
      const request = this.request;
      const options = currentCompletions(this.view.state);
      // ViewPlugin.update must not dispatch. A new query or menu supersedes this
      // close, even when its source text happens to equal the previous language's.
      queueMicrotask(() => {
        if (!this.destroyed && generation === this.generation && request === this.request
          && this.view.plugin(lifetime) === this
          && (options.length ? currentCompletions(this.view.state) === options
            : currentCompletions(this.view.state).length === 0)) this.close();
      });
    }

    close() {
      if (this.destroyed) return;
      this.generation++;
      this.request++;
      closeCompletion(this.view);
    }

    destroy() {
      this.destroyed = true;
      this.generation++;
      this.request++;
    }
  });

  const source: CompletionSource = async context => {
    const view = context.view;
    const owner = view?.plugin(lifetime);
    if (!view || !owner) return null;
    const current = owner.begin(context);
    if (!current()) return null;
    try {
      const result = await serverCompletionSource(context);
      if (!result || !current()) return null;
      const guarded: CompletionResult = {
        ...result,
        // The server filters by the prefix before the caret. The replacement
        // range may also include a suffix, which must not be filtered again.
        filter: false,
        validFor: undefined,
        update: undefined,
        map: () => null,
        options: result.options.map(option => ({
          ...option,
          apply(target, completion, from, to) {
            // Also guard acceptance during the microtask before a stale menu is
            // closed. Keep the official source's textEdit range and insertion.
            if (target !== view || !current()) return;
            if (typeof option.apply === 'function') option.apply(target, completion, from, to);
            else target.dispatch({
              ...insertCompletionText(target.state, option.apply ?? option.label, from, to),
              annotations: pickedCompletion.of(completion),
            });
          },
        })),
      };
      return guarded;
    } catch {
      if (current()) owner.queueClose();
      return null;
    }
  };

  return {
    // Override the language's keyword/snippet sources and any document-word
    // source. basicSetup supplies the standard completion keymap.
    extension: [autocompletion({ override: [source] }), lifetime],
    close(view: EditorView) { view.plugin(lifetime)?.close(); },
  };
}
