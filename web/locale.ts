export type Locale = 'en' | 'zh-CN';
export const defaultLocale: Locale = 'en';

export type RuntimeIssue = { type: 'wasmTrap' | 'executionFailed' };

export type CompilerFailure = 'compilerLoadFailed' | 'compilerCrashed' | 'invalidWasm';

export function runtimeErrorMessage(locale: Locale, issue: RuntimeIssue): string {
  return messages[locale][issue.type];
}

export function normalizeLocale(value: unknown): Locale {
  return value === 'zh-CN' ? value : defaultLocale;
}

const en = {
  description: 'Browser-based C/C++ compiler',
  switchLocale: 'Switch interface language to Simplified Chinese',
  loadExample: 'Load example',
  compile: 'Compile',
  run: 'Run',
  compileRun: 'Compile & Run',
  stopRun: 'Stop the current task',
  diagnostics: 'Build diagnostics',
  download: 'Download .wasm',
  compilePassed: 'Compilation succeeded',
  input: 'Input',
  output: 'Output',
  manuallyStopped: 'Stopped manually',
  compilerLoadFailed: 'Could not load the compiler. Refresh to try again.',
  compilerCrashed: 'The compiler encountered an error. Refresh to try again.',
  unknownLanguage: 'Unknown compiler language: choose C or C++',
  invalidWasm: 'The compiler generated invalid Wasm. Please report this code.',
  runAborted: 'Aborted',
  exitCode: (code: number) => `Exit code ${code}`,
  wasmTrap: 'Runtime error (possible division by zero, integer division overflow, or memory or recursion limit)',
  executionFailed: 'Could not execute the program',
  referencesNotice: 'Confirmed references in this document only (including declarations)',
  referencesLoading: 'Searching…',
  referencesSearching: 'Searching for references…',
  referencesFailed: 'Could not find references. Try again.',
  referencesEmpty: 'No confirmed references found.',
  referencesCount: (count: number) => `${count} ${count === 1 ? 'reference' : 'references'}`,
};

export const messages: Record<Locale, typeof en> = {
  en,
  'zh-CN': {
    description: '浏览器端 C/C++ 编译器',
    switchLocale: '将界面语言切换为英语',
    loadExample: '载入示例',
    compile: '编译',
    run: '运行',
    compileRun: '编译运行',
    stopRun: '停止当前任务',
    diagnostics: '编译诊断',
    download: '下载 .wasm',
    compilePassed: '编译通过',
    input: '输入',
    output: '输出',
    manuallyStopped: '手动停止',
    compilerLoadFailed: '无法加载编译器，请刷新页面重试',
    compilerCrashed: '编译器异常，请刷新重试',
    unknownLanguage: '未知编译语言：请选择 C 或 C++',
    invalidWasm: '编译器生成了无效的 Wasm，请报告这段代码',
    runAborted: '中止',
    exitCode: code => `退出码 ${code}`,
    wasmTrap: '运行错误（可能是除零、整数除法溢出、内存或递归超限）',
    executionFailed: '无法执行程序',
    referencesNotice: '仅当前文档中可确认的引用（含声明）',
    referencesLoading: '查找中…',
    referencesSearching: '正在查找引用…',
    referencesFailed: '引用查找失败，请重试。',
    referencesEmpty: '未找到可确认的引用。',
    referencesCount: count => `${count} 处`,
  },
};

// CodeMirror uses English phrase keys as its default strings.
export const editorPhrases: Record<Locale, Record<string, string>> = {
  en: {},
  'zh-CN': {
    'Completions': '补全建议',
    'Control character': '控制字符',
    'Diagnostics': '诊断',
    'Find': '查找',
    'Find definition failed': '查找定义失败',
    'Finding references failed': '查找引用失败',
    'Fold line': '折叠行',
    'Folded lines': '已折叠行',
    'Formatting request failed': '格式化请求失败',
    'Go to line': '跳转到行',
    'New name': '新名称',
    'No diagnostics': '没有诊断',
    'Reference list': '引用列表',
    'Rename request failed': '重命名请求失败',
    'Replace': '替换',
    'Selection deleted': '已删除选区',
    'Signature request failed': '签名请求失败',
    'Unfold line': '展开行',
    'Unfolded lines': '已展开行',
    'all': '全部',
    'by word': '全字匹配',
    'close': '关闭',
    'current match': '当前匹配项',
    'folded code': '已折叠的代码',
    'go': '跳转',
    'match case': '区分大小写',
    'next': '下一个',
    'on line': '位于第',
    'previous': '上一个',
    'regexp': '正则表达式',
    'rename': '重命名',
    'replace': '替换',
    'replace all': '全部替换',
    'replaced $ matches': '已替换 $ 个匹配项',
    'replaced match on line $': '已替换第 $ 行的匹配项',
    'to': '至',
    'unfold': '展开',
  },
};
