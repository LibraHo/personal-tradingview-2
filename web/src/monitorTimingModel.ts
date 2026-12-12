import {browserInstance} from './browserModel';

type TimingCore={
  memory:WebAssembly.Memory;
  monitor_timing_input(length:number):number;
  monitor_timing_view():number;
  monitor_timing_len():number;
};
let core:TimingCore;
const encoder=new TextEncoder(), decoder=new TextDecoder();
export function monitorTiming<T>(operation:string,...args:unknown[]):T{
  core??=browserInstance() as unknown as TimingCore;
  const bytes=encoder.encode(JSON.stringify([operation,args]));
  const ptr=core.monitor_timing_input(bytes.length);
  new Uint8Array(core.memory.buffer,ptr,bytes.length).set(bytes);
  const output=core.monitor_timing_view();
  return JSON.parse(decoder.decode(new Uint8Array(core.memory.buffer,output,core.monitor_timing_len())));
}
