import wasm from './wasm/browser.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

let compiled: WebAssembly.Module;
const encoder=new TextEncoder(),decoder=new TextDecoder();
const chinese=new Intl.Collator('zh');
const amount=new Intl.NumberFormat('en-US');
const compact=new Intl.NumberFormat('en-US',{notation:'compact',maximumFractionDigits:1});
const price=new Intl.NumberFormat('en-US',{minimumFractionDigits:2,maximumFractionDigits:6});
export function browserInstance() {
  compiled ??= compileInlineWasm(wasm);
  let memory:WebAssembly.Memory;
  const instance=new WebAssembly.Instance(compiled,{browser:{
    compare_zh(a:number,alen:number,b:number,blen:number){
      const read=(p:number,n:number)=>decoder.decode(new Uint8Array(memory.buffer,p,n));
      return chinese.compare(read(a,alen),read(b,blen));
    },
    number_text(value:number,digits:number,ptr:number,capacity:number){
      const text=digits===-4?compact.format(value):digits===-2?amount.format(value):digits===-3?price.format(value):digits<0?String(value):value.toFixed(digits);
      return encoder.encodeInto(text,new Uint8Array(memory.buffer,ptr,capacity)).written;
    }
  }});
  memory=instance.exports.memory as WebAssembly.Memory;
  return instance.exports;
}
