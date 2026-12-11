import wasm from './wasm/browser.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

export type Theme = 'dark' | 'light';
type Result = Theme | null | 'error';
type State = {theme: Theme; ready: boolean; saving: boolean; error: string};
type Engine = {
  theme_init(light: boolean): void;
  theme_read(hidden: boolean): number;
  theme_cancel_read(): void;
  theme_read_complete(ticket: number, result: number): void;
  theme_write(): number;
  theme_write_complete(result: number): void;
  theme_value(): number;
  theme_ready(): number;
  theme_saving(): number;
  theme_error(): number;
};

const codes = {dark: 1, light: 2, error: 3};
const errors = ['', '读取共享主题失败，请稍后重试', '主题保存失败，请重试'];
let compiled: WebAssembly.Module;

export function createThemeModel(initial: Theme) {
  compiled ??= compileInlineWasm(wasm);
  const api = new WebAssembly.Instance(compiled).exports as unknown as Engine;
  api.theme_init(initial === 'light');
  return {
    state(): State {
      return {theme: api.theme_value() === 2 ? 'light' : 'dark', ready: Boolean(api.theme_ready()),
        saving: Boolean(api.theme_saving()), error: errors[api.theme_error()]};
    },
    read: api.theme_read,
    cancelRead: api.theme_cancel_read,
    finishRead(ticket: number, result: Result) { api.theme_read_complete(ticket, result ? codes[result] : 0); },
    write(): Theme | null {
      const value = api.theme_write();
      return value ? value === 2 ? 'light' : 'dark' : null;
    },
    finishWrite(result: Result) { api.theme_write_complete(result ? codes[result] : 0); },
  };
}
