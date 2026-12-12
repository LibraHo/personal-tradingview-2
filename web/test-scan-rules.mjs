import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {ruleText,ruleHint,checkText,auditHtml}=await loadTS('scanRuleModel');
const rule={left:{name:'SIXPULSE',line:'REDS',params:{slow:13,fast:8}},op:'reach',right:{name:'NUMBER',value:6}};
assert.equal(ruleText(rule),'当前：刚变六红');
assert.equal(ruleText({...rule,period:'15m',offset:1,op:'eq',temporal:'streak',min_count:2,max_count:3}),
  '15 分钟 · 上一根：六红，连续第 2–3 根');
assert.ok(ruleHint({...rule,op:'gte',right:{name:'NUMBER',value:4}}).endsWith('当前允许的红灯数：4、5、6。'));
assert.equal(checkText({left:6,right:6,previous_left:5.12344,previous_right:6,ok:true},rule,0),
  '条件 1：六脉 · 红灯数 6 ≥ 6；前一根 5.123（比较值 6）；满足');
const html=auditHtml({
  plan:{name:'编辑中'},execution_plan:{name:'快照 <img src=x>',version:5,periods:['1d'],rules:[rule],scope:{kind:'groups'}},
  market_sources:{US:{history:'历史',adjustment:'none',live:'推送源',calendar:'交易日'}},
  scope_snapshot:{basis:'submission_watchlists',selected_groups:[{id:'a',name:'A&B',symbol_count:0,symbols:[]}],
    missing_groups:['<script>'],empty_groups:['a']},
});
assert.ok(!html.includes('编辑中')&&!html.includes('<img')&&!html.includes('<script>'));
assert.ok(html.includes('A&amp;B（0 个，空组）')&&html.includes('&lt;script&gt;'));
assert.ok(html.includes('美股 历史 · 不复权 · 推送 推送源 · 日历 交易日'));
assert.ok(html.indexOf('slow = 13')>=0&&html.indexOf('slow = 13')<html.indexOf('fast = 8'));
assert.ok(auditHtml({plan:{},targets:[{groups:['甲','乙']},{groups:['乙','丙']}]}).includes('甲、乙、丙'));
console.log('Scanner rules and recorded job details passed');
