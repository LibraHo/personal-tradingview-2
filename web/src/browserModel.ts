import wasm from './wasm/browser.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

let compiled: WebAssembly.Module;
const encoder=new TextEncoder(),decoder=new TextDecoder();
const chinese=new Intl.Collator('zh');
const amount=new Intl.NumberFormat('en-US');
const compact=new Intl.NumberFormat('en-US',{notation:'compact',maximumFractionDigits:1});
const price=new Intl.NumberFormat('en-US',{minimumFractionDigits:2,maximumFractionDigits:6});
const exchangeClocks = new Map<number,Intl.DateTimeFormat>();
function exchangeWallTime(candidate:number,us:number) {
  let clock=exchangeClocks.get(us);
  if(!clock){
    clock=new Intl.DateTimeFormat('en-GB',{
      timeZone:us?'America/New_York':'Asia/Shanghai',year:'numeric',month:'2-digit',day:'2-digit',
      hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23',
    });
    exchangeClocks.set(us,clock);
  }
  const p=Object.fromEntries(clock.formatToParts(candidate).map(part=>[part.type,part.value]));
  return Date.UTC(+p.year,+p.month-1,+p.day,+p.hour,+p.minute,+p.second);
}
export function browserInstance() {
  compiled ??= compileInlineWasm(wasm);
  let memory:WebAssembly.Memory;
  const instance=new WebAssembly.Instance(compiled,{browser:{
    exchange_wall_time:exchangeWallTime,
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
