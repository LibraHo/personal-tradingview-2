import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {workspaceView,workspaceEntry}=await loadTS('workspaceModel');
const {transition}=await loadTS('workspaceNavigation');
const paper=input=>workspaceView('paper',input);
for(const market of ['US','CN']){
 assert.equal(transition('chart',market,'tab','paper').page,'paper');
 assert.equal(transition('paper',market,'tab','chart').page,'chart');
}
assert.equal(workspaceEntry('?view=paper',false,['1m']).view,'paper');
const bars=Array.from({length:100},(_,i)=>({time:60*(i+1),open:i+1,close:i+2,low:i+1,high:i+3,session:'regular'}));
const base={plan:true,market:'US',symbol:'US.AAPL',quiz:true,bars};
for(const seed of [0,1,60,61,4294967295]){
 const {indices,start,end}=paper({...base,seed});
 assert(start>=30&&end<=bars.length);
 assert.equal(end-start,10);
 assert.equal(indices[start-1],start-1);
}
assert(paper({...base,bars:bars.slice(0,39)}).error);
assert(paper({...base,option:true,multiplier:100}).error);
for(const [market,symbol,multiplier] of [['US','US.AAPL270115C200000',100],['CN','SH.10000001',10000]]){
 const order={market,initial:50000,symbol,ledger:'[]',qty:'2',time:1,buy:true,multiplier,fresh:true,
  quotes:{[symbol]:{symbol,price:1.5}}};
 assert(paper({...order,fresh:false}).error);
 const bought=paper(order);
 assert.equal(bought.cash,50000-3*multiplier);
 assert.deepEqual(bought.contracts,[symbol]);
 assert.equal(paper({...order,ledger:bought.ledger,buy:false,multiplier:1}).error,'同一合约乘数不一致');
 order.quotes[symbol].price=2;
 const closed=paper({...order,ledger:bought.ledger,buy:false});
 assert.equal(closed.realized,multiplier);
 assert.equal(closed.equity,50000+multiplier);
}
const chain={chain:true,market:'US',reference:200,contracts:[
 {code:'US.AAPL270115P200125',side:'PUT',strike:200.125},
 {code:'US.AAPL270115C200125',side:'CALL',strike:200.125},
 {code:'US.AAPL1270115C200125',side:'CALL',strike:200.125},
 {code:'US.AAPL270115C195000',side:'CALL',strike:195},
 {code:'SH.10000001',side:'CALL',strike:3},
]};
const {rows}=paper(chain);
assert.deepEqual(rows.map(row=>row.strike),[195,200.125]);
assert.equal(rows[1].nearest,true);
assert.deepEqual(rows[1].calls,['US.AAPL270115C200125','US.AAPL1270115C200125']);
assert.deepEqual(rows[1].puts,['US.AAPL270115P200125']);
assert.deepEqual(paper({...chain,search:'200.13'}).rows,[rows[1]]);
assert.deepEqual(paper({...chain,market:'CN'}).rows[0].calls,['SH.10000001']);
const lookup={candidates:true,owner:'US.AAPL',expiry:'2026-12-18',strike:'340'};
assert.deepEqual(paper(lookup).items.map(i=>i.code),['US.AAPL261218C340000','US.AAPL261218P340000']);
assert.equal(paper({...lookup,strike:'12.5'}).items[0].code,'US.AAPL261218C12500');
assert(paper({...lookup,expiry:'2026-02-30'}).error);
assert(paper({...lookup,strike:'0'}).error);
const leg={plan:true,market:'US',symbol:'US.AAPL261218C340000',owner:'US.AAPL',
 side:'C',option:true,multiplier:100,clock:[60,120,180,240],bars:[bars[3],bars[1],bars[4]]};
assert.deepEqual(paper(leg).frames,[[0,false],[1,true],[1,false],[2,true]]);
assert(paper({...leg,side:'P'}).error);
assert(paper({...leg,owner:'US.SPY'}).error);
assert(paper({...leg,clock:[600]}).error);
console.log('Paper trading WASM checks passed');
