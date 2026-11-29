import { Prec, StateEffect, StateField, type Text } from '@codemirror/state';
import { LSPPlugin } from '@codemirror/lsp-client';
import { EditorView, ViewPlugin, keymap, showPanel, type Panel, type ViewUpdate } from '@codemirror/view';
import { messages, type Locale } from './locale.ts';

interface Position { line: number; character: number }
interface ReferenceLocation {
  uri: string;
  range: { start: Position; end: Position };
}
interface ReferenceRow {
  readonly from: number;
  readonly to: number;
  readonly location: string;
  readonly before: string;
  readonly identifier: string;
  readonly after: string;
}
interface ReferenceResults {
  readonly current: () => boolean;
  readonly status: 'loading' | 'ready' | 'error';
  readonly rows: readonly ReferenceRow[];
}

export function documentReferences(enabled: () => boolean, locale: Locale) {
  const t = messages[locale];
  const setResults = StateEffect.define<ReferenceResults | null>();
  const results = StateField.define<ReferenceResults | null>({
    create: () => null,
    update(value, transaction) {
      // Close in the state transaction itself, not by dispatching from a view
      // update. Old offsets are never mapped through edits or reconfiguration.
      if (transaction.docChanged || transaction.reconfigured) return null;
      for (const effect of transaction.effects) {
        if (effect.is(setResults)) value = effect.value;
      }
      return value;
    },
    provide: field => showPanel.from(field, value => value ? createPanel : null),
  });

  const lifetime = ViewPlugin.fromClass(class {
    private readonly view: EditorView;
    private plugin: LSPPlugin | null;
    private generation = 0;
    private destroyed = false;

    constructor(view: EditorView) {
      this.view = view;
      this.plugin = LSPPlugin.get(view);
    }

    update(update: ViewUpdate) {
      const plugin = LSPPlugin.get(update.view);
      const replaced = plugin !== this.plugin;
      if (update.docChanged || update.transactions.some(transaction => transaction.reconfigured) || replaced) {
        this.generation++;
      }
      this.plugin = plugin;
      if (replaced) {
        const generation = this.generation;
        // An identity change not accompanied by a state reconfiguration still
        // closes the panel, without allowing this queued close to erase a new query.
        queueMicrotask(() => {
          if (!this.destroyed && generation === this.generation
            && this.view.plugin(lifetime) === this) this.close();
        });
      }
    }

    find(): boolean {
      const plugin = LSPPlugin.get(this.view);
      if (this.destroyed || !enabled() || !plugin?.client.serverCapabilities?.referencesProvider) {
        this.close();
        return false;
      }
      const source = this.view.state.doc;
      const position = this.view.state.selection.main.head;
      const generation = ++this.generation;
      const current = () => !this.destroyed && enabled() && generation === this.generation
        && this.view.plugin(lifetime) === this && this.view.state.doc === source
        && LSPPlugin.get(this.view) === plugin && !!plugin.client.serverCapabilities?.referencesProvider;
      // A new query replaces the old list immediately, including while loading.
      this.view.dispatch({ effects: setResults.of({ current, status: 'loading', rows: [] }) });
      void this.request(plugin, source, position, current);
      return true;
    }

    private async request(plugin: LSPPlugin, source: Text, position: number, current: () => boolean) {
      try {
        if (!current()) return;
        plugin.client.sync();
        const response = await plugin.client.request<object, ReferenceLocation[] | null>('textDocument/references', {
          textDocument: { uri: plugin.uri }, position: plugin.toPosition(position, source),
          context: { includeDeclaration: true },
        });
        // Check before even decoding coordinates: stale source lines can no
        // longer exist. Every row retains offsets in this exact source Text.
        if (!current()) return;
        if (response !== null && !Array.isArray(response)) throw new Error('Invalid references response');
        const filename = plugin.uri.slice(plugin.uri.lastIndexOf('/') + 1);
        const offset = (position: Position) => {
          if (!Number.isInteger(position.line) || !Number.isInteger(position.character)
            || position.line < 0 || position.line >= source.lines || position.character < 0
            || position.character > source.line(position.line + 1).length) throw new Error('Invalid reference position');
          return plugin.fromPosition(position, source);
        };
        const rows: ReferenceRow[] = [];
        for (const location of response ?? []) {
          if (location.uri !== plugin.uri) continue;
          if (!current()) return;
          const from = offset(location.range.start);
          const to = offset(location.range.end);
          if (to < from) throw new Error('Invalid reference range');
          const line = source.lineAt(from);
          const previewFrom = Math.max(line.from, from - 55);
          const previewTo = Math.min(line.to, Math.max(to, from + 65));
          rows.push({
            from, to,
            location: `${filename}:${line.number}:${[...line.text.slice(0, from - line.from)].length + 1}`,
            before: (previewFrom > line.from ? '…' : '') + source.sliceString(previewFrom, from),
            identifier: source.sliceString(from, Math.min(to, line.to)),
            after: source.sliceString(Math.min(to, line.to), previewTo) + (previewTo < line.to ? '…' : ''),
          });
        }
        if (current()) this.view.dispatch({ effects: setResults.of({ current, status: 'ready', rows }) });
      } catch {
        if (current()) this.view.dispatch({ effects: setResults.of({ current, status: 'error', rows: [] }) });
      }
    }

    close() {
      if (this.destroyed) return;
      this.generation++;
      if (this.view.state.field(results, false)) this.view.dispatch({ effects: setResults.of(null) });
    }

    destroy() {
      this.destroyed = true;
      this.generation++;
    }
  });

  function createPanel(view: EditorView): Panel {
    const dom = document.createElement('section');
    dom.className = 'cm-reference-panel';
    const heading = dom.appendChild(document.createElement('div'));
    heading.className = 'cm-reference-heading';
    const notice = heading.appendChild(document.createElement('span'));
    notice.className = 'cm-reference-notice';
    notice.textContent = t.referencesNotice;
    const count = heading.appendChild(document.createElement('span'));
    count.className = 'cm-reference-count';
    count.setAttribute('aria-live', 'polite');
    const close = heading.appendChild(document.createElement('button'));
    close.type = 'button';
    close.className = 'cm-reference-close';
    close.textContent = '×';
    const message = dom.appendChild(document.createElement('div'));
    message.className = 'cm-reference-message';
    message.setAttribute('role', 'status');
    const list = dom.appendChild(document.createElement('div'));
    list.className = 'cm-reference-list';
    list.setAttribute('role', 'listbox');
    list.tabIndex = 0;
    let model: ReferenceResults | null = null;
    let active = 0;
    let destroyed = false;
    const options: HTMLElement[] = [];
    const current = () => !destroyed && !!model?.current() && view.state.field(results, false) === model;
    const dismiss = () => {
      if (!current()) return;
      view.plugin(lifetime)?.close();
      view.focus();
    };
    const select = (index: number) => {
      if (!current() || !options.length) return;
      active = Math.max(0, Math.min(index, options.length - 1));
      options.forEach((option, index) => option.setAttribute('aria-selected', String(index === active)));
      list.setAttribute('aria-activedescendant', options[active].id);
      options[active].scrollIntoView({ block: 'nearest' });
    };
    const jump = (index: number) => {
      if (!current()) return;
      const row = model?.rows[index];
      if (!row) return;
      view.dispatch({
        selection: { anchor: row.from, head: row.to },
        effects: EditorView.scrollIntoView(row.from, { y: 'center' }),
        userEvent: 'select.reference',
      });
      view.focus();
    };
    close.addEventListener('click', dismiss);
    dom.addEventListener('keydown', event => {
      if (event.key === 'F12' && event.shiftKey) {
        event.preventDefault();
        event.stopPropagation();
        view.plugin(lifetime)?.find();
        return;
      }
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        dismiss();
        return;
      }
      if (event.target !== list || !current()) return;
      if (event.key === 'ArrowDown') select(active + 1);
      else if (event.key === 'ArrowUp') select(active - 1);
      else if (event.key === 'Home') select(0);
      else if (event.key === 'End') select(options.length - 1);
      else if (event.key === 'Enter' || event.key === ' ') jump(active);
      else return;
      event.preventDefault();
      event.stopPropagation();
    });

    function render() {
      const next = view.state.field(results, false) ?? null;
      if (next === model) return;
      const panelFocused = dom.contains(document.activeElement);
      // Check at the DOM commit as well as at the asynchronous response boundary.
      model = next;
      list.replaceChildren();
      options.length = 0;
      list.removeAttribute('aria-activedescendant');
      if (!current() || !model) return;
      active = 0;
      count.textContent = model.status === 'loading' ? t.referencesLoading : t.referencesCount(model.rows.length);
      message.textContent = model.status === 'loading' ? t.referencesSearching
        : model.status === 'error' ? t.referencesFailed
          : model.rows.length === 0 ? t.referencesEmpty : '';
      message.hidden = !message.textContent;
      list.hidden = model.rows.length === 0;
      const renderedModel = model;
      model.rows.forEach((row, index) => {
        const option = document.createElement('div');
        option.className = 'cm-reference-row';
        option.id = `cm-reference-${panelId}-${index}`;
        option.setAttribute('role', 'option');
        option.setAttribute('aria-selected', String(index === active));
        const location = option.appendChild(document.createElement('span'));
        location.className = 'cm-reference-location';
        location.textContent = row.location;
        const preview = option.appendChild(document.createElement('span'));
        preview.className = 'cm-reference-preview';
        const before = preview.appendChild(document.createElement('span'));
        before.textContent = row.before;
        const identifier = preview.appendChild(document.createElement('strong'));
        identifier.textContent = row.identifier;
        const after = preview.appendChild(document.createElement('span'));
        after.textContent = row.after;
        option.addEventListener('click', () => {
          if (model !== renderedModel || !current()) return;
          select(index);
          jump(index);
        });
        options.push(option);
        list.appendChild(option);
      });
      if (options.length) list.setAttribute('aria-activedescendant', options[0].id);
      if (panelFocused && current()) (list.hidden ? close : list).focus();
    }

    const panelId = ++nextPanelId;
    render();
    return {
      dom,
      mount() { if (current()) (list.hidden ? close : list).focus(); },
      update() { render(); },
      destroy() { destroyed = true; },
    };
  }

  return {
    extension: [results, lifetime, Prec.high(keymap.of([
      { key: 'Shift-F12', run: view => view.plugin(lifetime)?.find() ?? false, preventDefault: true },
      { key: 'Escape', run: view => {
        if (!view.state.field(results, false)) return false;
        view.plugin(lifetime)?.close();
        view.focus();
        return true;
      } },
    ]))],
    close(view: EditorView) { view.plugin(lifetime)?.close(); },
  };
}

let nextPanelId = 0;
