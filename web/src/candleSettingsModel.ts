import {browserInstance} from './browserModel';
import type {CandleAppearance} from './candleAppearance';

type Market = 'CN' | 'US';
type Engine = {
  memory: WebAssembly.Memory;
  candle_settings_input(size:number):number;
  candle_settings_output():number;
  candle_settings_event():number;
};
let instance: Engine;
const encoder = new TextEncoder(), decoder = new TextDecoder();
export function candleSettings<T>(action:string, market?:Market, appearance?:CandleAppearance):T {
  instance ??= browserInstance() as unknown as Engine;
  const data=encoder.encode(JSON.stringify({action,market,appearance}));
  const ptr=instance.candle_settings_input(data.length);
  new Uint8Array(instance.memory.buffer,ptr,data.length).set(data);
  const size=instance.candle_settings_event();
  return JSON.parse(decoder.decode(new Uint8Array(instance.memory.buffer,instance.candle_settings_output(),size)));
}
