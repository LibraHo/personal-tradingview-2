import wasm from './wasm/ticket.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

type Row = Record<string, any>;
type Ticket = 'stock_ticket' | 'sell_fraction' | 'sell_stop' | 'template_buy' |
  'template_stop' | 'close_stock' | 'cancel_ticket' | 'option_ticket' | 'option_holding_stop';
type Engine = Record<Ticket, () => void> & {
  memory: WebAssembly.Memory;
  option_panel_controls(): void;
  option_panel_reset(unmount:boolean):void;
  option_panel_begin(kind:number):number;
  option_panel_finish(kind:number,token:number,success:boolean):boolean;
  option_panel_cancel_size(token:number):void;
  ticket_cents(value: number): number;
  option_stop_valid(price: number, tolerance: number, market: boolean): number;
};

let compiled: WebAssembly.Module;
const decoder = new TextDecoder();
function runtime() {
  let core: Engine;
  let input: Row = {}, output: Row = {}, error = '';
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

  core = new WebAssembly.Instance(compiled ??= compileInlineWasm(wasm), {ticket: {
    get_number: (p: number, n: number) => Number(read(p, n)),
    get_bool: (p: number, n: number) => Boolean(read(p, n)),
    equals: (p: number, n: number, v: number, m: number) => read(p, n) === name(v, m),
    copy_value: (p: number, n: number, v: number, m: number) => write(p, n, read(v, m)),
    set_text: (p: number, n: number, v: number, m: number) => write(p, n, name(v, m)),
    set_number: write,
    set_true: (p: number, n: number) => write(p, n, true),
    set_fixed: (p: number, n: number, v: number, digits: number) => write(p, n, v.toFixed(digits)),
    fixed_number: (value: number, digits: number) => Number(value.toFixed(digits)),
    reject: (p: number, n: number) => { error = name(p, n); },
  }}).exports as unknown as Engine;
  function evaluate<T>(fields: Row, apply: (core: Engine) => T) {
    input = fields;
    output = {};
    error = '';
    try {
      const value = apply(core);
      return {value, patch: output, error};
    } finally {
      input = output = {};
    }
  }
  return {core, evaluate};
}

let shared: ReturnType<typeof runtime>;
const engine = () => (shared ??= runtime()).core;

export function checkedTicket(kind: Ticket, fields: Row): {body: Row; error?: never} | {error: string; body?: never} {
  const result = (shared ??= runtime()).evaluate(fields, core => core[kind]());
  return result.error ? {error: result.error} : {body: result.patch};
}

export const enum OptionQuery {Quote, Dates, Chain, Nearest, Size}

type OptionControls = {
  submit?: true; close?: true; holdingStop?: true; fraction?: true;
  stopBasis?: number; multiplier: number; premium?: number; bid?: string; mid?: string; ask?: string;
};
export function optionPanelControls(fields: Row): OptionControls {
  return (shared ??= runtime()).evaluate({...fields, integerQty: Number.isInteger(fields.qty)},
    c => c.option_panel_controls()).patch as OptionControls;
}

export function optionPanelRequests() {
  const {core, evaluate} = runtime();
  const base = {nil: null, no: false};
  return {
    reset(unmount = false) {
      return evaluate({...base, emptyDates: [], emptyContracts: []}, c => c.option_panel_reset(unmount)).patch;
    },
    begin(kind: OptionQuery, fields: Row) {
      return evaluate({...base, emptyDates: [], emptyContracts: [], ...fields}, c => c.option_panel_begin(kind));
    },
    finish(kind: OptionQuery, token: number, success: boolean, fields: Row) {
      return evaluate({...base, ...fields}, c => c.option_panel_finish(kind, token, success));
    },
    cancelSize(token: number) { core.option_panel_cancel_size(token); }
  };
}
export function ticketBody(kind: Exclude<Ticket, 'template_stop' | 'option_ticket'>, fields: Row) {
  const result = checkedTicket(kind, fields);
  if (!result.body) throw Error(result.error);
  return result.body;
}
export const ticketCents = (value: number) => engine().ticket_cents(value);
export const optionStopValid = (price: number, tolerance: number, market: boolean) =>
  !!engine().option_stop_valid(price, tolerance, market);
