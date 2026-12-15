import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {browserInstance}=await loadTS('browserModel');
const row=(symbol,id)=>({symbol,id,period:'15m',period_label:'15 分钟',mode:'regular',
  completed:'2026-12-14T14:00:00Z',display_time:'12/14'});
const other=row('SH.600000','report');
const target=row('US.QQQ','draw-levels-demo');
function archive(symbol){
  const w=browserInstance();
  const text=p=>new TextDecoder().decode(new Uint8Array(w.memory.buffer,p,w.archive_output_len()));
  return {
    page(reports,next=null,older=false){
      assert.ok(w.archive_begin(older));
      const bytes=new TextEncoder().encode(JSON.stringify({reports,next,symbol}));
      const p=w.archive_input(bytes.length);
      new Uint8Array(w.memory.buffer,p,bytes.length).set(bytes);
      const offset=w.archive_page();
      assert.ok(offset>=0);
      return text(w.archive_rows(offset));
    },
    select:i=>JSON.parse(text(w.archive_selection(i))),
    footer:()=>text(w.archive_footer())
  };
}
const stock=archive(target.symbol);
assert.equal(stock.page([other,row('US.QQQM','other')],4),'');
assert.match(stock.page([other,target],null,true),/查看画线/);
assert.deepEqual(stock.select(0),{id:target.id,chart:{symbol:target.symbol,period:'15m',mode:'regular'}});
const all=archive();
const html=all.page([other,target]);
assert.match(html,/SH\.600000/);
assert.match(html,/US\.QQQ/);
assert.equal(all.select(1).id,target.id);
assert.equal(stock.select(0).id,target.id);
const empty=archive('US.MSFT');
assert.equal(empty.page([target]),'');
assert.match(empty.footer(),/当前股票暂无/);
console.log('Stock scope, older pages, original chart context and all-stock history passed');
