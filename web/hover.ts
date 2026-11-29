import { LSPPlugin } from '@codemirror/lsp-client';
import { EditorView, hoverTooltip } from '@codemirror/view';

interface HoverResult {
  contents: { kind: 'plaintext' | 'markdown'; value: string };
  range: {
    start: { line: number; character: number };
    end: { line: number; character: number };
  };
}

export function sourceHover(enabled: () => boolean) {
  return [
    hoverTooltip(async (view, position) => {
      const plugin = LSPPlugin.get(view);
      if (!enabled() || !plugin?.client.serverCapabilities?.hoverProvider) return null;
      const source = view.state.doc;
      try {
        plugin.client.sync();
        const result = await plugin.client.request<object, HoverResult | null>('textDocument/hover', {
          textDocument: { uri: plugin.uri }, position: plugin.toPosition(position, source),
        });
        if (!result || !enabled() || view.state.doc !== source || LSPPlugin.get(view) !== plugin) return null;
        return {
          pos: plugin.fromPosition(result.range.start, source),
          end: plugin.fromPosition(result.range.end, source),
          above: true,
          create() {
            const dom = document.createElement('div');
            dom.className = 'cm-lsp-hover-tooltip cm-lsp-documentation';
            const content = result.contents.kind === 'markdown' ? dom : dom.appendChild(document.createElement('code'));
            // The client sanitizes both Markdown and syntax-highlighted HTML.
            content.innerHTML = plugin.docToHTML(result.contents);
            return { dom };
          },
        };
      } catch {
        return null;
      }
    }, { hideOn: transaction => transaction.docChanged }),
    EditorView.theme({
      '.cm-lsp-hover-tooltip': {
        maxWidth: 'min(640px, calc(100vw - 24px))',
        maxHeight: 'min(480px, calc(100dvh - 32px))',
        overflow: 'auto',
      },
      '.cm-lsp-hover-tooltip pre': { whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' },
      '.cm-lsp-hover-tooltip code': { fontFamily: 'var(--font-mono)' },
    }),
  ];
}
