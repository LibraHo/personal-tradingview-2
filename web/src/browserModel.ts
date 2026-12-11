import wasm from './wasm/browser.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

let compiled: WebAssembly.Module;
const encoder=new TextEncoder();
export function browserInstance() {
  compiled ??= compileInlineWasm(wasm);
  let memory:WebAssembly.Memory;
  const instance=new WebAssembly.Instance(compiled,{browser:{
    number_text(value:number,digits:number,ptr:number,capacity:number){
      const text=digits<0?String(value):value.toFixed(digits);
      return encoder.encodeInto(text,new Uint8Array(memory.buffer,ptr,capacity)).written;
    }
  }});
  memory=instance.exports.memory as WebAssembly.Memory;
  return instance.exports;
}
