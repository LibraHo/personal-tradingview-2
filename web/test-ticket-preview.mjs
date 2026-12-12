// Send WASM tickets through the real Rust normalizer using only the local FakeBroker.
// No HTTP, OpenD or commit calls. Even "REAL" here is the synthetic fixture account.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {loadTS} from './test-load-ts.mjs';
const {createTradeDesk,ticketBody,checkedTicket}=await loadTS('tradeTicket');
const code='US.SNDK',order_id='900000000000000001';
const stock={code,side:'BUY',qty:'2',kind:'NORMAL',session:'RTH',tif:'DAY',limit:'99.5'};
const option=checkedTicket('option_ticket',{code:'US.SNDK991231C100000',side:'BUY',qty:2,limit:'2.50',
 env:'REAL',stopRequested:true,stopPrice:'2.10',stopMode:'STOP_LIMIT',tolerance:'0.05'});
assert.ok(option.body,option.error);
const requests=[
 ticketBody('stock_ticket',stock),
 ticketBody('stock_ticket',{...stock,editing:{order_id}}),
 ticketBody('cancel_ticket',{order_id}),
 ticketBody('close_stock',{code,position:{qty:100},kind:'MARKET'}),
 ...['STOP','STOP_LIMIT','TRAILING_STOP','TRAILING_STOP_LIMIT'].map(kind=>ticketBody('stock_ticket',{
  ...stock,kind,side:'SELL',trigger:'98',limit:'97',trailType:'PERCENTAGE',trail:'2.5',spread:'0.1'})),
 ticketBody('template_buy',{code,template:{name:'fixture',mode:'STOP',percent:2.5,qty:2,tolerance:0.15},limit:100}),
 option.body
];
const fixture=`
import sys,json
sys.path.insert(0,'tests')
from test_trading import TradingTests
from test_options import OptionsTests, CODE
from contextlib import ExitStack
with ExitStack() as cleanup:
    stock, option = TradingTests(), OptionsTests()
    for case in (stock, option):
        case.setUp()
        cleanup.callback(case.tearDown)
        acc = case.broker.accounts()[1]['acc_id']
        case.engine.unlock('fixture', acc, 'fixture-only')
    original = dict(order_id='900000000000000001',code='US.SNDK',qty=3,dealt_qty=0,
        price=98,trd_side='BUY',order_type='NORMAL',order_status='SUBMITTED',session='RTH',time_in_force='DAY')
    results = []
    for body in json.load(sys.stdin):
        stock.broker.rows = [original] if body.get('order_id') else []
        case = option if body.get('code') == CODE else stock
        results.append(case.engine.preview('fixture',dict(body,acc_id=acc,env='REAL')))
    assert all(case.broker.calls == [('unlock',)] for case in (stock, option))
    print(json.dumps(results))
`;
const replies=JSON.parse(execFileSync(process.env.PYTHON||'python',['-c',fixture],{
 cwd:new URL('../',import.meta.url),input:JSON.stringify(requests),encoding:'utf8'}));
assert.equal(replies.length,requests.length);
for(const [i,reply] of replies.entries()){
 const desk=createTradeDesk(),account=reply.order.acc_id,now=reply.expires-15;
 const context={account,expected:account,env:'REAL',authenticated:true,selected:true,now,unlock:{acc_id:account,expires:now+60}};
 desk.quick(true);
 const token=desk.request(desk.generation(),context);
 const result=desk.preview(token,{...context,...reply,request:requests[i]});
 assert.ok(result.immediate,requests[i].order_type||requests[i].action);
 if(reply.order.protection?.trigger_price)assert.equal(result.protectionBasis,'固定触发价 $2.10');
}
console.log(requests.length,'offline WASM tickets matched gateway previews');
