import wasm from './wasm/ticket.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

type Row = Record<string, any>;
type Ticket = 'stock_ticket' | 'sell_fraction' | 'sell_stop' | 'template_buy' |
  'template_stop' | 'close_stock' | 'cancel_ticket' | 'option_ticket' | 'option_holding_stop';
type Engine = Record<Ticket, () => void> & {
  memory: WebAssembly.Memory;
  ticket_cents(value: number): number;
  option_stop_valid(price: number, tolerance: number, market: boolean): number;
};

let core: Engine;
let input: Row, output: Row, error: string;
const decoder = new TextDecoder();
function name(ptr: number, len: number) {
  return decoder.decode(new Uint8Array(core.memory.buffer, ptr, len));
}
function read(ptr: number, len: number) {
  const key = name(ptr, len), dot = key.indexOf('.');
  return dot < 0 ? input[key] : input[key.slice(0, dot)]?.[key.slice(dot + 1)];
}
function write(ptr: number, len: number, value: unknown) {
  const key = name(ptr, len), dot = key.indexOf('.');
  if (dot < 0) output[key] = value;
  else (output[key.slice(0, dot)] ??= {})[key.slice(dot + 1)] = value;
}
function engine() {
  core ??= new WebAssembly.Instance(compileInlineWasm(wasm), {ticket: {
    get_number: (p: number, n: number) => Number(read(p, n)),
    get_bool: (p: number, n: number) => Boolean(read(p, n)),
    equals: (p: number, n: number, v: number, m: number) => read(p, n) === name(v, m),
    copy_value: (p: number, n: number, v: number, m: number) => write(p, n, read(v, m)),
    set_text: (p: number, n: number, v: number, m: number) => write(p, n, name(v, m)),
    set_number: write,
    set_true: (p: number, n: number) => write(p, n, true),
    fixed_number: (value: number, digits: number) => Number(value.toFixed(digits)),
    reject: (p: number, n: number) => { error = name(p, n); },
  }}).exports as unknown as Engine;
  return core;
}

export function checkedTicket(kind: Ticket, fields: Row): {body: Row; error?: never} | {error: string; body?: never} {
  input = fields;
  output = {};
  error = '';
  try {
    engine()[kind]();
    return error ? {error} : {body: output};
  } finally {
    input = output = {};
  }
}
export function ticketBody(kind: Exclude<Ticket, 'template_stop' | 'option_ticket'>, fields: Row) {
  const result = checkedTicket(kind, fields);
  if (!result.body) throw Error(result.error);
  return result.body;
}
export const ticketCents = (value: number) => engine().ticket_cents(value);
export const optionStopValid = (price: number, tolerance: number, market: boolean) =>
  !!engine().option_stop_valid(price, tolerance, market);
