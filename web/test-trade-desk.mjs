import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {createTradeDesk}=await loadTS('tradeTicket');
const desk=createTradeDesk();
const account='sample',env='SIMULATE';
const access={authenticated:true,selected:true,account,expected:account,env,now:100};
const request={action:'PLACE',code:'US.AAPL',side:'BUY',qty:2,order_type:'NORMAL',session:'RTH',time_in_force:'DAY',price:25};
const preview={...access,request,action:'PLACE',order:{...request,acc_id:account,env},expires:120,preview_id:'test',operation_id:'once'};
const accounts=[{acc_id:'another',trd_env:'REAL'},{acc_id:account,trd_env:env}];
assert.equal(desk.account(accounts,''),account);
assert.equal(desk.account(accounts,'another'),'another');
assert.equal(desk.account(accounts.slice(0,1),''),'');
assert.equal(desk.status(access).enabled,true);
const locked={...access,env:'REAL',unlock:{acc_id:account,expires:101}};
assert.equal(desk.status(locked).realEnabled,true);
assert.ok(!desk.status({...locked,now:101}).enabled);
assert.ok(!desk.status({...locked,account:'another'}).enabled);
assert.equal(desk.status({...access,journal:[{state:'ACCEPTED'},{state:'UNKNOWN'}]}).blocked,true);
assert.ok(!desk.status({...access,journal:[{state:'SENDING'}]}).enabled);
assert.deepEqual(desk.ticket({kind:'NORMAL',env,enabled:true,qty:'12',limit:'3.5'}).kinds,{NORMAL:true,MARKET:true});
assert.equal(desk.ticket({kind:'NORMAL',env,enabled:true,qty:'12',limit:'3.5'}).amount,42);
assert.deepEqual(desk.ticket({kind:'STOP',env:'REAL',option:true}).kinds,{NORMAL:true,STOP:true,STOP_LIMIT:true});
assert.ok(!desk.ticket({kind:'STOP',env:'REAL',enabled:true}).buy);
assert.deepEqual(desk.order({order_status:'SUBMITTED',order_type:'MARKET'},true),{cancel:true});
assert.deepEqual(desk.order({order_status:'FILLED_ALL',order_type:'NORMAL'},true),{});
assert.deepEqual(desk.order({order_status:'FILLED_PART',order_type:'NORMAL'},true),{cancel:true,modify:true});
assert.deepEqual(desk.journal({state:'UNKNOWN',created:40},false,100),{pending:true,acknowledge:true});
assert.deepEqual(desk.journal({state:'UNKNOWN',created:41},false,100),{pending:true});
assert.throws(()=>desk.presets([0],[1],100));
assert.throws(()=>desk.presets([1],[100],100));
assert.throws(()=>desk.presets([1.5],[2],100));
desk.presets([1,100],[1,2.5],100);
assert.equal(desk.beginRead({...access,authenticated:false}).token,0);
const noAccount=desk.beginRead({authenticated:true});
assert.equal(noAccount.state,'state');
assert.equal(noAccount.snapshot,undefined);
desk.cancelRead();
const encoded='账户 +&';
const old=desk.beginRead({...access,account:encoded});
assert.equal(old.snapshot,'snapshot?acc_id='+encodeURIComponent(encoded)+'&env=SIMULATE');
assert.equal(old.journal,'journal?acc_id='+encodeURIComponent(encoded)+'&env=SIMULATE');
desk.cancelRead();
const read=desk.beginRead({...access,account:encoded});
desk.finishRead(old.token);
assert.ok(!desk.readCurrent(old.token));
assert.ok(desk.readCurrent(read.token));
assert.equal(desk.beginRead(access).token,0);
assert.ok(desk.action(0));
assert.ok(!desk.action(1));
assert.ok(desk.wait(100));
assert.throws(()=>desk.wait(16000),/账户刷新/);
desk.finishRead(read.token);
assert.ok(!desk.wait(17000));
assert.equal(desk.beginRead(access).token,0);
desk.end();
const beginQuote=()=>desk.beginQuote(desk.generation(),{...access,ticker:'BRK.B'});
const reply={code:'US.BRK.B',last_price:400};
assert.deepEqual(beginQuote(),{code:reply.code,path:'quote?code=US.BRK.B'});
desk.quoteContext(reply.code);
assert.deepEqual(desk.finishQuote({reply}),{quote:reply,limit:400});
beginQuote();
desk.quoteContext('US.AAPL');
desk.quoteContext(reply.code);
assert.ok(!desk.quoteCurrent());
assert.deepEqual(desk.finishQuote({reply}),{});
beginQuote();
assert.deepEqual(desk.finishQuote({reply,followTicket:true}),{quote:reply});
beginQuote();
assert.throws(()=>desk.finishQuote({reply:{code:'US.AAPL'}}),/行情代码/);

const start=()=>desk.request(desk.generation(),access);
assert.throws(()=>desk.request(desk.generation(),{...access,fromBook:true,bookPrice:'12',price:13}),/盘口/);
desk.quick(true);
let token=start();
assert.ok(desk.preview(token,preview).immediate);
assert.deepEqual(desk.commit(token,preview),{preview_id:'test',operation_id:'once'});
assert.throws(()=>desk.commit(token,preview),/重新预览/);
token=start();
desk.quick(false);
assert.ok(!desk.preview(token,preview).immediate);
assert.throws(()=>desk.commit(token,{...preview,now:120}),/过期/);
token=start();
desk.reset();
assert.throws(()=>desk.preview(token,preview),/切换/);
token=start();
assert.throws(()=>desk.preview(token,{...preview,order:{acc_id:'another',env}}),/切换/);
assert.throws(()=>desk.preview(token,{...preview,order:{acc_id:account,env:'REAL'}}),/切换/);
desk.quick(true);
assert.ok(!desk.preview(token,{...preview,hidden:true}).immediate);
assert.throws(()=>desk.commit(token,{...preview,hidden:true}),/重新核对/);
token=start();
desk.preview(token,preview);
assert.throws(()=>desk.commit(token,{...preview,blocked:true}),/状态/);
assert.ok(desk.result({state:'UNKNOWN',kind:'CANCEL'}).warning.includes('不要重复下单'));
const other=createTradeDesk();
assert.ok(!other.preview(other.request(other.generation(),access),preview).immediate);

// Option selection and read-only requests run in a separate WASM instance per panel.
{
  const {optionCode,optionChoices,optionPanelRequests,OptionQuery:Q}=await loadTS('tradeTicket');
  const panel=optionPanelRequests();
  const code='US.SPY261016C500000';
  assert.ok(optionCode(code));
  assert.ok(optionCode('US.BRK.B261016P1'));
  for(const invalid of ['US.SPY','US.261016P1','US.SPY261016C','US.SPY261016P12345678901','US.SPY261016X1'])
    assert.equal(optionCode(invalid),false);
  const rows=[['CALL',500],['PUT',410],['CALL',450],['CALL',450]]
    .map(([option_type,strike_price],i)=>({option_type,strike_price,code:String(i)}));
  const calls=optionChoices(rows,'CALL');
  assert.deepEqual(calls,[rows[2],rows[3],rows[0]]);
  assert.equal(calls[0],rows[2]);
  const dates=panel.begin(Q.Dates,{ticker:'BRK.B'});
  assert.equal(dates.path,'options?code=US.BRK.B');
  const empty=panel.finish(Q.Dates,dates.token,true,{ticker:'BRK.B',reply:{expirations:[]}});
  assert.equal(empty.patch.error,'US.BRK.B 暂无可选到期日');
  const chain=panel.begin(Q.Chain,{ticker:'US.A+B',value:'2026-10-16'});
  assert.equal(chain.path,'options?code=US.A%2BB&expiry=2026-10-16');
  const nearest=panel.begin(Q.Nearest,{ticker:'SPY',expiry:'2026-10-16',value:'CALL'});
  assert.equal(nearest.path,'options/nearest?code=US.SPY&expiry=2026-10-16&direction=CALL');
  assert.equal(panel.finish(Q.Chain,chain.token,true,{reply:{contracts:rows}}).accepted,false);
  assert.equal(panel.finish(Q.Nearest,nearest.token,true,{reply:{contract:{code}}}).nextQuote,code);
  const missing=panel.begin(Q.Nearest,{ticker:'SPY',expiry:'2026-10-16',value:'PUT'});
  const {patch}=panel.finish(Q.Nearest,missing.token,true,{reply:{}});
  assert.equal(patch.loading,false);
  assert.ok(patch.error);
  const quote=panel.begin(Q.Quote,{value:code});
  assert.equal(quote.path,'quote?code='+code);
  const account='测试 account+1&';
  const size=panel.begin(Q.Size,{account,env:'SIMULATE',code,side:'BUY',fraction:'1/4',limit:'1.50',validQuote:true});
  assert.equal(size.path,'options/size?'+new URLSearchParams({acc_id:account,env:'SIMULATE',code,side:'BUY',fraction:'1/4',price:'1.50'}));
  assert.equal(size.delay,250);
  panel.reset();
  assert.equal(panel.finish(Q.Size,size.token,true,{reply:{qty:42}}).accepted,false);
  assert.equal(panel.finish(Q.Quote,quote.token,true,{reply:{code}}).accepted,false);
}

// Disabled commands have no callable slot. User and broker data stay text.
{
 const stock={code:'US.BRK.B',stock_name:'</strong><button data-slot="0">',qty:4,can_sell_qty:3,cost_price_valid:true,cost_price:100,nominal_price:101};
 const option={code:'US.SPY261016C500000',qty:2,can_sell_qty:0};
 const order={code:stock.code,order_id:'98765432109876543210',order_status:'SUBMITTED',order_type:'NORMAL',last_err_msg:'<img onerror=alert(1)>'};
 const template={name:'cost & <stop>'};
 const held={id:'A',config:template,state:'PAUSED',message:'check first'};
 const pending={id:'J',created:41,kind:'PLACE',state:'UNKNOWN',payload:{code:stock.code,qty:1,side:'BUY'}};
 const fields={...access,enabled:true,realEnabled:true,env:'REAL',busy:false,prefs:{stops:[2.5],templates:[template]},
  snapshot:{positions:[stock,option],orders:[order],protections:[held]},journal:[]};
 const view=desk.ledger({...fields,tab:'positions'});
 const slot=(view,kind)=>Object.keys(view.kinds).find(key=>view.kinds[key]===kind);
 assert.equal(view.rows[slot(view,'resume')],held);
 assert.equal(view.rows[slot(view,'template')],stock);
 assert.equal(view.args[slot(view,'template')],template);
 assert.equal(view.args[slot(view,'stop')],2.5);
 assert.deepEqual(Object.keys(view.kinds).filter(k=>view.kinds[k]==='sell').map(k=>view.args[k]),[.25,.5,1]);
 assert.match(view.html,/&lt;button/);
 assert.match(view.html,/cost &amp; &lt;stop&gt;/);
 assert.match(view.html,/期权止损请在期权面板设置/);
 const orders=desk.ledger({...fields,tab:'orders'});
 assert.equal(orders.rows[slot(orders,'cancel')],order);
 assert.equal(orders.rows[slot(orders,'modify')],order);
 assert.ok(orders.html.includes(order.order_id)&&!orders.html.includes('<img'));
 const locked=desk.ledger({...fields,tab:'orders',enabled:false,realEnabled:false});
 assert.deepEqual(Object.values(locked.kinds),['positions','orders','journal']);
 const journal=now=>desk.ledger({...fields,journal:[pending],tab:'journal',now});
 assert.equal(slot(journal(100),'acknowledge'),undefined);
 const after=journal(101);
 assert.equal(after.rows[slot(after,'acknowledge')],pending);
 assert.ok(after.html.includes('结果待核对'));
}

// A preview must remain the one the user saw, with continuous quick consent.
{
 const d=createTradeDesk();
 assert.deepEqual(d.selection(accounts,account),{selected:true,env});
 assert.deepEqual(d.selection([{acc_id:account,trd_env:'INVALID'}],account),{env:'SIMULATE'});
 d.quick(true);
 const token=d.request(d.generation(),access);
 d.quick(false);d.quick(true);
 assert.ok(!d.preview(token,preview).immediate);
 assert.equal(d.expiry({...preview,token}).submit,true);
 assert.equal(d.expiry({...preview,token,preview_id:'different'}).expired,true);
 assert.throws(()=>d.commit(token,{...preview,preview_id:'different'}),/重新预览/);
 assert.equal(d.expiry({...preview,token}).expired,true);
 assert.ok(!d.journal({state:'SENDING',created:1},false,100).acknowledge);
}

// A symbol switch keeps pending operations visible but cannot close the new
// editor. Account switches, including A -> B -> A, discard the earlier receipt.
{
 const d=createTradeDesk(),epoch=d.accountEpoch(),token=d.generation();
 const reply={id:'op',kind:'PLACE',state:'SENDING',payload:{acc_id:account,env,code:'US.AAPL'}};
 const receipt=(change={})=>d.receipt(epoch,token,{...access,mode:'commit',operation_id:'op',reply,...change});
 assert.equal(receipt().finish,true);
 assert.equal(receipt().row,reply);
 assert.match(receipt().warning,/不要重复/);
 assert.ok(!receipt({mode:'reconcile'}).notice);
 assert.equal(receipt({mode:'reconcile',reply:{...reply,state:'RECONCILED'}}).notice,'已找到券商记录');
 for(const change of [{account:'other'},{env:'REAL'},{operation_id:'wrong'}]){
  assert.ok(!receipt(change).row);
  assert.ok(!receipt(change).finish);
 }
 d.reset();
 assert.equal(receipt().row,reply);
 assert.ok(!receipt().finish);
 assert.ok(!receipt().notice);
 d.leaveAccount();d.leaveAccount();
 assert.deepEqual(receipt(),{});
}

// Quick consent applies only to the submitted ticket, including order IDs,
// stop settings and fractional prices. The chart symbol is not the ticket.
{
 const d=createTradeDesk();
 const check=(body,order,action=body.action)=>{
  d.quick(true);
  const token=d.request(d.generation(),access);
  return d.preview(token,{...preview,action,request:body,order:{acc_id:account,env,...order}});
 };
 for(const diff of [{qty:1},{code:'US.MSFT'},{side:'SELL'},{price:25.01},{session:'ETH'},
                    {time_in_force:'GTC'},{order_type:'MARKET'},{close_position:true}]){
  assert.throws(()=>check(request,{...request,...diff}),/预览内容/);
  assert.throws(()=>d.commit(d.generation(),preview),/重新预览/);
 }
 assert.throws(()=>check(request,request,'CANCEL'),/预览内容/);
 const cancel={action:'CANCEL',order_id:42};
 assert.ok(check(cancel,{order_id:'42'}).immediate);
 assert.throws(()=>check(cancel,{order_id:'43'}),/预览内容/);
 const modify={...request,action:'MODIFY',order_id:'42'};
 assert.ok(check(modify,modify).immediate);
 assert.throws(()=>check(modify,{...modify,order_id:'43'}),/预览内容/);
 const stop={...request,side:'SELL',order_type:'STOP',aux_price:0.7125};
 assert.equal(check(stop,{...stop,price:0}).trigger,'$0.7125');
 assert.throws(()=>check(stop,{...stop,aux_price:0.71}),/预览内容/);
 const fixed={...request,code:'US.SPY261016C500000',protection:{percent:2.5,mode:'STOP',trigger_price:2.1}};
 assert.equal(check(fixed,fixed).protectionBasis,'固定触发价 $2.10');
 const relative={...request,protection:{percent:2.5,mode:'STOP_LIMIT',tolerance:0.05}};
 assert.equal(check(relative,relative).protectionBasis,'按新增成交均价下浮 2.5%');
 assert.throws(()=>check(fixed,{...fixed,protection:{...fixed.protection,trigger_price:2.2}}),/预览内容/);
 assert.throws(()=>check(relative,request),/预览内容/);
}
