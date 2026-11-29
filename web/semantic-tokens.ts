import { Prec, StateEffect, type EditorState, type Text } from '@codemirror/state';
import { highlightingFor } from '@codemirror/language';
import { LSPPlugin, type LSPClientExtension } from '@codemirror/lsp-client';
import { Decoration, ViewPlugin, type DecorationSet, type EditorView, type ViewUpdate } from '@codemirror/view';
import { tags } from '@lezer/highlight';

const tokenTags = {
  variable: tags.variableName,
  parameter: tags.variableName,
  function: tags.function(tags.variableName),
  type: tags.typeName,
  namespace: tags.namespace,
  property: tags.propertyName,
  method: tags.function(tags.propertyName),
};
const setTokens = StateEffect.define<{ source: Text; decorations: DecorationSet }>();

function decorations(state: EditorState, data: number[], legend: string[]): DecorationSet {
  if (data.length % 5) return Decoration.none;
  const ranges = [];
  let line = 0, character = 0;
  for (let i = 0; i < data.length; i += 5) {
    const [deltaLine, deltaCharacter, length, kind] = data.slice(i, i + 4);
    if (![deltaLine, deltaCharacter, length, kind].every(value => Number.isSafeInteger(value) && value >= 0)) return Decoration.none;
    line += deltaLine;
    character = deltaLine ? deltaCharacter : character + deltaCharacter;
    if (line >= state.doc.lines) return Decoration.none;
    const sourceLine = state.doc.line(line + 1);
    if (!length || character + length > sourceLine.length) return Decoration.none;
    const tag = tokenTags[legend[kind] as keyof typeof tokenTags];
    const classes = tag && highlightingFor(state, [tag]);
    if (classes) ranges.push(Decoration.mark({ class: classes }).range(sourceLine.from + character, sourceLine.from + character + length));
  }
  return Decoration.set(ranges, true);
}

const tokens = ViewPlugin.fromClass(class {
  decorations: DecorationSet = Decoration.none;
  private timer: number | undefined;
  private destroyed = false;

  private readonly view: EditorView;

  constructor(view: EditorView) {
    this.view = view;
    this.schedule();
  }

  update(update: ViewUpdate) {
    if (update.docChanged) {
      this.decorations = Decoration.none;
      this.schedule();
    }
    for (const transaction of update.transactions) {
      for (const effect of transaction.effects) {
        if (effect.is(setTokens) && effect.value.source === this.view.state.doc) this.decorations = effect.value.decorations;
      }
    }
  }

  private schedule() {
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => { void this.request(); }, 120);
  }

  private async request() {
    const plugin = LSPPlugin.get(this.view);
    const provider = plugin?.client.serverCapabilities?.semanticTokensProvider;
    if (this.destroyed || !plugin || !provider || !provider.full) return;
    const source = this.view.state.doc;
    try {
      plugin.client.sync();
      const result = await plugin.client.request<object, { data: number[] } | null>('textDocument/semanticTokens/full', {
        textDocument: { uri: plugin.uri },
      });
      if (!result || this.destroyed || this.view.state.doc !== source || LSPPlugin.get(this.view) !== plugin) return;
      this.view.dispatch({ effects: setTokens.of({ source, decorations: decorations(this.view.state, result.data, provider.legend.tokenTypes) }) });
    } catch {
      // The syntax highlighter remains available if semantic analysis fails.
    }
  }

  destroy() {
    this.destroyed = true;
    clearTimeout(this.timer);
  }
}, { decorations: plugin => plugin.decorations });

export const semanticTokens: LSPClientExtension = {
  clientCapabilities: {
    textDocument: {
      semanticTokens: {
        requests: { full: true }, tokenTypes: Object.keys(tokenTags), tokenModifiers: [], formats: ['relative'],
        overlappingTokenSupport: false, multilineTokenSupport: false,
      },
    },
  },
  // Put semantic marks inside syntax marks, so the active theme's semantic
  // class overrides an incorrect syntax classification without custom CSS.
  editorExtension: Prec.highest(tokens),
};
