import {browserInstance} from './browserModel';
import type {AnalysisChart} from './MarketAnalysis';

export type PendingReport = {id:string; chart:AnalysisChart};
type Action = 'restore'|'start'|'submitted'|'rejected'|'done'|'failed';
type Decision = {effect:'ignore'|'submit'|'watch'|'done'|'failed'|'invalid';busy:boolean;clear:boolean};
type Kernel = {memory:WebAssembly.Memory;archive_input(length:number):number;report_background():number;archive_output_len():number};

export function createBackgroundReport(saved:PendingReport|null) {
  const wasm=browserInstance() as unknown as Kernel;
  const encoder=new TextEncoder(), decoder=new TextDecoder();
  function step(action:Action, task:PendingReport|null=null, aborted=false, savedId?:string) {
    // Chart settings and report bodies stay in the host, including any extra V1 fields.
    const bytes=encoder.encode(JSON.stringify({action,id:task?.id,symbol:task?.chart?.symbol,aborted,savedId}));
    const input=wasm.archive_input(bytes.length);
    new Uint8Array(wasm.memory.buffer,input,bytes.length).set(bytes);
    const ptr=wasm.report_background();
    const data=new Uint8Array(wasm.memory.buffer,ptr,wasm.archive_output_len());
    const decision=JSON.parse(decoder.decode(data)) as Decision;
    return {...decision,pending:decision.effect==='watch'?task:null};
  }
  return {step,initial:step('restore',saved)};
}
