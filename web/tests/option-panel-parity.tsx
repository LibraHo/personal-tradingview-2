import { flushSync } from 'react-dom';
import { createRoot } from 'react-dom/client';
import Original from 'frozen-option-panel';
import Current from '../src/OptionsPanel';

const host = document.querySelector<HTMLDivElement>('#panel')!;
const delay = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
const settle = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
const expiry = '2026-10-16';
const call = 'US.SPY261016C500000', put = 'US.SPY261016P500000';
const contracts = [call, put].map((code, i) => ({code, option_type: i ? 'PUT' : 'CALL', strike_price: 500, option_standard_type: 'STANDARD'}));
const quote = (code: string) => ({code, stock_type: 'OPTION', option_type: code === call ? 'CALL' : 'PUT',
  strike_time: expiry, option_strike_price: 500, option_contract_multiplier: 100,
  ask_price: 3.375, bid_price: 2.625, last_price: 3, update_time: '10:15'});
const label = (name: string) => host.querySelector<HTMLInputElement | HTMLSelectElement>(`[aria-label="${name}"]`)!;
function input(name: string, value: string) {
  const node = label(name);
  if (!node || node.matches(':disabled')) throw Error('inaccessible field '+name);
  const select = node instanceof HTMLSelectElement;
  Object.getOwnPropertyDescriptor(select ? HTMLSelectElement.prototype : HTMLInputElement.prototype, 'value')!.set!.call(node, value);
  node.dispatchEvent(new Event(select ? 'change' : 'input', {bubbles:true}));
}
function click(name: string) {
  const button = Array.from(host.querySelectorAll('button')).find(b => b.textContent === name);
  if (!button || button.matches(':disabled')) throw Error('inaccessible button '+name);
  button.click();
}
async function exercise(Panel: typeof Current) {
  type Call = {path:string; resolve:(v:unknown)=>void; reject:(e:Error)=>void};
  const pending: Call[] = [], paths:string[] = [], orders:unknown[] = [], states:string[] = [];
  let changes = 0, root = createRoot(host);
  const position = {code:put, qty:2, can_sell_qty:2, cost_price:4};
  const trading = {canTrade:true, busy:false, env:'REAL', account:'offline'};
  const render = () => flushSync(() => root.render(<Panel api={path => {
    paths.push(path);
    return new Promise((resolve, reject) => pending.push({path, resolve, reject}));
  }} underlying="US.SPY" positions={[position]} quantities={[1,2]}
    {...trading} quick={false} onOrder={body => orders.push(body)} onSelectionChange={() => changes++}
    onSaveQuantities={async () => {}}/>));
  const record = async (name: string) => {
    await settle();
    document.body.dataset.progress = name;
    states.push(JSON.stringify({name, text:host.textContent, controls:Array.from(host.querySelectorAll('input,select,button')).map(n => [
      n.getAttribute('aria-label'), (n as HTMLInputElement).value, n.matches(':disabled'), n.getAttribute('aria-pressed')
    ]), paths, orders, changes}));
  };
  const next = (prefix: string) => {
    const request = pending.shift();
    if (!request?.path.startsWith(prefix)) throw Error('expected '+prefix+', got '+request?.path);
    return request;
  };
  const dates = (values: string[]) => next('options?code=').resolve({expirations:values});
  const load = async () => {
    click('读取到期日'); dates([expiry]); await settle();
    input('期权到期日', expiry); next('options?code=US.SPY&expiry=').resolve({contracts}); await settle();
  };
  render(); await record('initial');
  click('读取到期日'); const oldDates = next('options?code=US.SPY'); await record('pending dates');
  input('期权标的','QQQ'); await settle(); click('读取到期日');
  oldDates.reject(Error('stale dates')); await record('late dates');
  dates([]); await record('empty dates');
  input('期权标的','SPY'); await settle(); click('读取到期日'); dates([expiry]); await settle();
  input('期权到期日',expiry); const oldChain = next('options?code=US.SPY&expiry=');
  input('期权标的','QQQ'); oldChain.resolve({contracts}); await record('late chain');
  input('期权标的','SPY'); await settle(); await load(); await record('current chain');
  click('最近 Call'); const oldNearest = next('options/nearest?');
  input('期权标的','QQQ'); oldNearest.resolve({contract:contracts[0]}); await record('late nearest');
  input('期权标的','SPY'); await settle(); await load(); click('最近 Put');
  next('options/nearest?').resolve({contract:contracts[1],underlying_price:499,update_time:'10:14'});
  await record('nearest quote loading');
  next('quote?code='+put).resolve(quote(put)); await record('buy ask filled');
  if (label('期权限价').value !== '3.38') throw Error('incorrect ask rounding');
  click('1/4 仓'); await delay(360); const oldSize = next('options/size?'); await record('measuring');
  input('期权限价','3.50'); await delay(360); const newSize = next('options/size?');
  newSize.resolve({cash_basis:10000,budget:2500,fee_reserve:5,qty:7}); await record('new size');
  oldSize.reject(Error('stale size')); await record('late size');
  if (label('期权张数').value !== '7') throw Error('incorrect current size');
  click('买入 7 张'); await record('preview');
  input('期权限价','4.10'); await delay(360); next('options/size?').reject(Error('current size failed')); await record('size failure');
  click('卖出已有多头'); await settle(); click('最近 Put'); next('options/nearest?').reject(Error('current nearest failed'));
  await record('nearest failure');
  input('期权合约',''); await settle(); input('期权合约',put);
  next('quote?code='+put).resolve(quote(put)); await record('sell bid filled');
  if (label('期权限价').value !== '2.63') throw Error('incorrect bid rounding');
  input('期权张数','2'); await settle(); click('期权全部平仓'); await record('full close');
  input('期权止损价','2.40'); await settle(); click('给已有持仓挂止损'); await record('holding stop');
  position.can_sell_qty=1.9; render(); await record('partial available');
  input('期权张数','1'); await settle(); click('卖出 1 张'); await record('partial sell');
  click('买入'); await settle(); click('买入 1 张 ＋ 成交后止损'); await record('protected buy');
  input('期权止损价','2.411'); await record('invalid stop precision');
  trading.env='SIMULATE'; render(); await record('simulated with pending stop');
  click('清空止损'); await record('simulated normal order');
  trading.canTrade=false; render(); await record('trading unavailable');
  trading.canTrade=true; trading.busy=true; render(); await record('busy fieldset');
  trading.busy=false; trading.account=''; render(); await record('no sizing account');
  input('期权张数','1.5'); await record('fractional contracts');
  input('期权张数','0'); await record('zero contracts');
  click('用买一价'); await record('use bid');
  click('中间价'); await record('use midpoint');
  click('用卖一价'); await record('use ask');
  click('刷新快照并清空限价');
  next('quote?code='+put).resolve({...quote(put),bid_price:null,ask_price:0,option_contract_multiplier:null});
  await record('missing book and multiplier');
  click('刷新快照并清空限价'); const oldQuote = next('quote?code='+put);
  input('期权标的','QQQ'); oldQuote.resolve(quote(put)); await record('late quote');
  click('读取到期日'); const abandoned = next('options?code=US.QQQ');
  root.unmount(); root = createRoot(host); render(); await record('remount');
  abandoned.reject(Error('stale mount')); await record('late previous mount');
  if (orders.length !== 5 || pending.length) throw Error('unexpected effects');
  root.unmount();
  return states;
}
try {
  const expected = await exercise(Original), actual = await exercise(Current);
  for (let i=0;i<expected.length;i++) {
    if (expected[i] !== actual[i]) {
      const a = JSON.parse(expected[i]), b = JSON.parse(actual[i]);
      const field = Object.keys(a).find(key => JSON.stringify(a[key]) !== JSON.stringify(b[key]))!;
      throw Error(a.name+' '+field+' differs: '+JSON.stringify(a[field])+' vs '+JSON.stringify(b[field]));
    }
  }
  document.body.dataset.result = String(expected.length);
} catch (e) { document.body.dataset.error = String(e); }
