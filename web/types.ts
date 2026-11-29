import type { CompilerFailure, Locale, RuntimeIssue } from './locale.ts';

export interface Diagnostic { line?: number; column?: number; message: string }
export interface Execution { ok: boolean; output: string; stderr: string; exitCode?: number; error?: string; issue?: RuntimeIssue; duration: number }
export type Language = 'c' | 'cpp';
export type Task = { id: number; locale?: Locale; input?: string } & (
  | { action: 'compile' | 'compile-run'; source: string; language: Language }
  | { action: 'run'; bytes: Uint8Array<ArrayBuffer> }
);
export type Action = Task['action'];
export type WorkerMessage =
  | { type: 'ready' }
  | { type: 'failure'; id?: number; reason: CompilerFailure }
  | { type: 'diagnostic'; id: number; diagnostic: Diagnostic }
  | { type: 'compiled'; id: number; bytes: Uint8Array<ArrayBuffer>; duration: number }
  | ({ type: 'result'; id: number } & Execution);
export type CompileResult = { ok: true; bytes: Uint8Array<ArrayBuffer> } | { ok: false; diagnostic: Diagnostic };
