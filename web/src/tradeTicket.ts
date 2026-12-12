import wasm from './wasm/ticket.wasm?url&inline';
import {compileInlineWasm} from './inlineWasm';

type Row = Record<string, any>;
type Ticket = 'stock_ticket' | 'sell_fraction' | 'sell_stop' | 'template_buy' |
  'template_stop' | 'close_stock' | 'cancel_ticket' | 'option_ticket' | 'option_holding_stop';
type Engine = Record<Ticket, () => void> & {
  memory: WebAssembly.Memory;
  desk_reset(): void;
  desk_generation(): number;
  desk_quick(value: boolean): void;
  desk_begin_read(): number;
  desk_read_current(token: number): boolean;
  desk_finish_read(token: number): void;
  desk_cancel_read(): void;
  desk_begin_quote(generation: number): void;
  desk_quote_context(): void;
  desk_quote_current(): boolean;
  desk_finish_quote(): void;
  desk_action(now: number): boolean;
  desk_end(): void;
  desk_wait(now: number): boolean;
  desk_account(): void;
  desk_selection(): void;
  desk_leave_account(): void;
  desk_account_epoch(): number;
  desk_receipt(epoch:number,token:number): void;
  desk_status(): void;
  desk_ledger(): void;
  desk_order_names(): void;
  desk_order_row(): void;
  desk_journal_row(): void;
  desk_ticket(): void;
  desk_presets(): void;
  desk_request(token: number): number;
  desk_preview(token: number): void;
  desk_commit(token: number): void;
  desk_expiry(): void;
  desk_result(): void;
  option_code():boolean;
  option_choices(count:number):number;
  option_panel_controls(): void;
  option_panel_reset(unmount:boolean):void;
  option_panel_begin(kind:number):number;
  option_panel_finish(kind:number,token:number,success:boolean):boolean;
  option_panel_cancel_size(token:number):void;
  ticket_cents(value: number): number;
  option_stop_valid(price: number, tolerance: number, market: boolean): number;
};

const dollars=new Intl.NumberFormat('en-US',{style:'currency',currency:'USD',maximumFractionDigits:2});
export const tradeMoney=(v:unknown)=>v==null?'—':dollars.format(Number(v));
let compiled: WebAssembly.Module;
const decoder = new TextDecoder(), encoder = new TextEncoder();
function runtime() {
  let core: Engine;
  let input: Row = {}, output: Row = {}, error = '';
  function name(ptr: number, len: number) {
    return decoder.decode(new Uint8Array(core.memory.buffer, ptr, len));
  }
  function read(ptr: number, len: number) {
    const key = name(ptr, len);
    if (!key.includes('.')) return input[key];
    return key.split('.').reduce((value, part) => value?.[part], input);
  }
  function write(ptr: number, len: number, value: unknown) {
    const key = name(ptr, len), dot = key.indexOf('.');
    if (dot < 0) output[key] = value;
    else (output[key.slice(0, dot)] ??= {})[key.slice(dot + 1)] = value;
  }

  core = new WebAssembly.Instance(compiled ??= compileInlineWasm(wasm), {ticket: {
    get_text: (p:number,n:number,destination:number,capacity:number,format:number)=>{
      const value=read(p,n);
      const formatted=format===1?String(value??''):format===2?tradeMoney(value):
        format===3?new Date(value*1000).toLocaleTimeString('zh-CN',{hour12:false}):String(value);
      const bytes=encoder.encode(formatted);
      if(bytes.length<=capacity)new Uint8Array(core.memory.buffer,destination,bytes.length).set(bytes);
      return bytes.length;
    },
    get_number: (p: number, n: number) => Number(read(p, n)),
    get_bool: (p: number, n: number) => Boolean(read(p, n)),
    same: (p: number, n: number, v: number, m: number) => read(p,n) === read(v,m),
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

export function optionCode(code:string) {
  return !!(shared ??= runtime()).evaluate({code}, c=>c.option_code()).value;
}

export function optionChoices<T>(contracts:T[],direction:string):T[] {
  const {patch,value}= (shared ??= runtime()).evaluate({contracts,direction},c=>c.option_choices(contracts.length));
  return Array.from({length:value},(_,index)=>patch.items[index] as T);
}

export function optionPanelRequests() {
  const {core, evaluate} = runtime();
  const base = {nil: null, no: false};
  return {
    reset(unmount = false) {
      return evaluate({...base, emptyDates: [], emptyContracts: []}, c => c.option_panel_reset(unmount)).patch;
    },
    begin(kind: OptionQuery, fields: Row) {
      const {value:token,patch:{path,delay,...patch}}=evaluate({...base, emptyDates: [], emptyContracts: [], ...fields}, c => c.option_panel_begin(kind));
      return {token,path:path as string,delay:delay as number|undefined,patch};
    },
    finish(kind: OptionQuery, token: number, success: boolean, fields: Row) {
      const {value,patch:{nextQuote,...patch}}=evaluate({...base, ...fields}, c => c.option_panel_finish(kind, token, success));
      return {accepted:!!value,nextQuote:nextQuote as string|undefined,patch};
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


export function tradeOrderNames():Record<string,string> {
  return (shared ??= runtime()).evaluate({},core=>core.desk_order_names()).patch;
}

export type LedgerView={
  html:string;
  kinds:Record<string,string>;
  rows?:Record<string,Row>;
  args?:Record<string,any>;
};

// Keep request ownership separate for each mounted desk, including embedded charts.
export function createTradeDesk() {
  const {core, evaluate} = runtime();
  core.desk_reset();
  function call<T>(input: Row, run: (core: Engine) => T) {
    const result = evaluate(input, run);
    if (result.error) throw Error(result.error);
    return result;
  }
  return {
    reset: core.desk_reset,
    leaveAccount: core.desk_leave_account,
    accountEpoch: core.desk_account_epoch,
    selection: (accounts:Row[],account:string)=>call({accounts,account},c=>c.desk_selection()).patch,
    receipt: (epoch:number,token:number,fields:Row)=>call(fields,c=>c.desk_receipt(epoch,token)).patch,
    generation: core.desk_generation,
    quick: core.desk_quick,
    beginRead(fields: Row) {
      const {value:token,patch}=call(fields,c=>c.desk_begin_read());
      return {token,state:patch.state,snapshot:patch.snapshot,journal:patch.journal};
    },
    readCurrent: core.desk_read_current,
    finishRead: core.desk_finish_read,
    cancelRead: core.desk_cancel_read,
    beginQuote: (generation:number,fields:Row)=>call(fields,c=>c.desk_begin_quote(generation)).patch,
    quoteContext: (symbol?:string)=>call({symbol},c=>c.desk_quote_context()),
    quoteCurrent: core.desk_quote_current,
    finishQuote: (fields:Row)=>call(fields,c=>c.desk_finish_quote()).patch,
    action: core.desk_action,
    end: core.desk_end,
    wait: (now: number) => call({}, c=>c.desk_wait(now)).value,
    account: (accounts: Row[], previous: string): string => call({accounts, previous}, c=>c.desk_account()).patch.account,
    status: (fields: Row) => call(fields, c=>c.desk_status()).patch,
    ledger: (fields:Row)=>call(fields,c=>c.desk_ledger()).patch as LedgerView,
    order: (order: Row, enabled: boolean) => call({order,enabled}, c=>c.desk_order_row()).patch,
    journal: (row: Row, busy: boolean, now: number) => call({row,busy,now}, c=>c.desk_journal_row()).patch,
    ticket: (fields: Row) => call(fields, c=>c.desk_ticket()).patch,
    presets(quantities: number[], stops: number[], max: number) {
      call({quantities,stops,max}, c=>c.desk_presets());
    },
    request: (generation: number, fields: Row) => call(fields,c=>c.desk_request(generation)).value,
    preview: (token: number, fields: Row) => call(fields,c=>c.desk_preview(token)).patch,
    commit: (token: number, fields: Row) => call(fields,c=>c.desk_commit(token)).patch,
    expiry: (fields: Row) => call(fields,c=>c.desk_expiry()).patch,
    result: (fields: Row) => call(fields,c=>c.desk_result()).patch,
  };
}
