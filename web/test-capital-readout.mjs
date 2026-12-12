import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {capitalReply,capitalReadout}=await loadTS('capitalFlow');
const data={points:[{time:1,trade_date:'2026-06-08',values:{主力:1}}],cycle:'intraday',currency:'USD',
 trade_date:'2026-06-08',sample_count:12,excluded_count:3,gap:true};
const good=capitalReply('A',undefined,{ok:true,data});
assert.equal(good.data,data);
assert.equal(good.error,'');
const failure=capitalReply('A',good,{ok:false,data:{detail:'权限不足'}});
assert.equal(failure.data,data);
assert.equal(failure.error,'权限不足');
assert.equal(capitalReply('B',good,{ok:false,failure:'offline'}).data,undefined);
assert.equal(capitalReply('A',good,{ok:true,data:{}}).error,'资金指标读取失败');
const stale=capitalReply('A',failure,{ok:true,data:{...data,stale:true}});
assert.equal(stale.error,'资金流更新暂停，保留上次结果');
assert.equal(capitalReply('A',stale,{ok:true,data}).error,'');
const flow=(result,issue,hover,date)=>capitalReadout('CAPITAL_FLOW','US.AAPL','5m',{display:'delta'},result,issue,hover,date);
assert.equal(flow().message,'正在读取…');
assert.equal(flow(failure,'设置错误').message,'设置错误');
assert.equal(flow(failure).role,'alert');
assert.equal(flow(failure).message,'权限不足');
assert.equal(flow({data:{points:[]}},undefined,-1).message,'暂无符合口径的成交数据');
assert.equal(flow(good,undefined,-1).message,'所指位置暂无指标数据');
assert.match(flow(good).message,/当前图表无对应数据点/);
const selected=flow(good,undefined,0,data.trade_date);
assert.equal(selected.message,'2026-06-08 · 万美元');
assert.equal(selected.divisor,10000);
assert.equal(selected.title,'资金流 · 单根净流入 · 官方');
const vwap=capitalReadout('CLASSIFIED_VWAP','US.AAPL','5m',{direction:'sell'},good);
assert.equal(vwap.title,'分类 VWAP · 主动卖出');
assert.equal(vwap.coverage.zone,'America/New_York');
assert.equal(vwap.coverage.suffix,' · 12 笔 · 已过滤 3 笔 · 发现缺口，已重新累计 · 美东时间');
const daily=capitalReadout('CLASSIFIED_VWAP','SH.600519','240m',null,
 {data:{points:[],daily_points:data.points}},undefined,0,data.trade_date);
assert.match(daily.coverage.text,/已采集 1 个交易日/);
assert.equal(daily.message,'2026-06-08 · 不复权成交价');
