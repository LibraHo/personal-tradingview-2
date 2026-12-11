import wasm from './wasm/browser.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

let compiled: WebAssembly.Module;
export function browserInstance() {
  compiled ??= compileInlineWasm(wasm);
  return new WebAssembly.Instance(compiled).exports;
}
