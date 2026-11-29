import { forEachDiagnostic, setDiagnosticsEffect } from '@codemirror/lint';
import type { EditorState } from '@codemirror/state';
import { Decoration, ViewPlugin, WidgetType, type DecorationSet, type EditorView, type ViewUpdate } from '@codemirror/view';

class ErrorMessage extends WidgetType {
  readonly message: string;
  constructor(message: string) { super(); this.message = message; }

  eq(other: ErrorMessage) { return this.message === other.message; }

  toDOM() {
    const element = document.createElement('span');
    element.className = 'cm-errorLens';
    element.textContent = this.message.replace(/\s+/g, ' ');
    element.title = this.message;
    element.setAttribute('role', 'note');
    return element;
  }
}

function decorations(state: EditorState): DecorationSet {
  const messages = new Map<number, string[]>();
  forEachDiagnostic(state, (diagnostic, from) => {
    if (diagnostic.severity !== 'error') return;
    const line = state.doc.lineAt(from);
    const existing = messages.get(line.from);
    if (existing) existing.push(diagnostic.message);
    else messages.set(line.from, [diagnostic.message]);
  });
  const ranges = [];
  for (const [from, errors] of messages) {
    ranges.push(Decoration.line({ class: 'cm-errorLine' }).range(from));
    ranges.push(Decoration.widget({ widget: new ErrorMessage(errors.join(' · ')), side: 1 }).range(state.doc.lineAt(from).to));
  }
  return Decoration.set(ranges, true);
}

// Read the official lint state instead of maintaining a second diagnostics list.
// This also honors the LSP integration's stale-result filtering and edit clears.
export const errorLens = ViewPlugin.fromClass(class {
  decorations: DecorationSet;

  constructor(view: EditorView) { this.decorations = decorations(view.state); }

  update(update: ViewUpdate) {
    if (update.docChanged || update.transactions.some(transaction =>
      transaction.effects.some(effect => effect.is(setDiagnosticsEffect)))) {
      this.decorations = decorations(update.state);
    }
  }
}, { decorations: plugin => plugin.decorations });
