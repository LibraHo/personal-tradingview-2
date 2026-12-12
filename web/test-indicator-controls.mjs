import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {catalog,pinnedPeriods,toggleChartSlot,togglePeriodScope,routeIndicators,panePolicy,
 newPythonInput,languageExample,prepareCustom}=await loadTS('indicatorControls');
assert.deepEqual(pinnedPeriods(null),['5m','15m','60m','1d','1w']);
assert.deepEqual(pinnedPeriods([]),[]);
assert.deepEqual(pinnedPeriods(['1mo','5m','5m','bad'],'1d'),['5m','1d','1mo']);
assert.deepEqual(toggleChartSlot([2,0],1),[0,1,2]);
assert.deepEqual(togglePeriodScope(['1d','5m','1w'],'1d'),['5m','1w']);
assert.equal(panePolicy('ORB5','separate').pane,'main');
assert.equal(panePolicy('EMA','separate').locked,false);
assert.equal(panePolicy('MACD','main','separate').pane,'separate');
assert.deepEqual(panePolicy('WR').bounds,{minValue:-100,maxValue:0});
const rows=['PYTHON','CHIEF_RESONANCE','CHIEF_RESONANCE_PANE','CAPITAL_FLOW','ORB5','RSI']
 .map((name,i)=>({name,id:String(i),visible:i!==5,charts:i===1?[1]:undefined,periods:i===2?[]:undefined}));
const route=(slot,available,history=false)=>routeIndicators(rows,slot,'5m',history,undefined,ind=>({
 pane:panePolicy(ind.name).pane,available:ind!==rows[2]||available,fixed:ind===rows[2]?'5m':undefined,
}));
const inactive=route(0,false);
assert.equal(inactive.raw,false);
assert.equal(inactive.resonanceUnavailable,true);
assert.deepEqual(inactive.active,[rows[0],rows[3],rows[4]]);
assert.equal(inactive.capital[0],rows[3]);
assert.equal(inactive.python[0],rows[0]);
assert.equal(inactive.opening[0],rows[4]);
assert.equal(inactive.separateCount,2);
assert.equal(route(0,false,true).raw,true);
assert.equal(route(1,true).resonanceName,'CHIEF_RESONANCE');
assert.equal(route(0,true).resonanceName,'CHIEF_RESONANCE_PANE');
assert.equal(route(0,true).raw,true);
const py=languageExample('python',catalog.formula);
assert.equal(languageExample('formula',py),catalog.formula);
assert.equal(languageExample('formula','edited'),'edited');
for(const name of ['_value','toString','fast','f'.repeat(33)])assert.ok(newPythonInput(name,{fast:12}).error);
assert.deepEqual(newPythonInput(' fast_2 ',{}),{name:'fast_2',value:1});
assert.throws(()=>prepareCustom([{name:'CUSTOM',title:'Demo'}],'formula',' demo ','C',''),/已添加/);
assert.throws(()=>prepareCustom([],'python','demo',py,'{'),/JSON/);
assert.deepEqual(prepareCustom([],'formula',' Demo ',' C ',''),{name:'CUSTOM',title:'Demo',code:'C'});
const {capitalRequest,capitalSettings,capitalPoll}=await loadTS('capitalFlow');
assert.equal(capitalRequest('CAPITAL_FLOW','{}','SH.600519','240m'),'/api/capital-flow?symbol=SH.600519&cycle=day');
assert.equal(capitalRequest('CLASSIFIED_VWAP','{}','US.AAPL','5m'),'/api/classified-vwap?symbol=US.AAPL&small=10000&medium=50000&large=200000&direction=all');
assert.throws(()=>capitalSettings('CLASSIFIED_VWAP','{"small":50000}','US.AAPL'),/递增/);
assert.equal(capitalPoll('US.AAPL','240m',['CLASSIFIED_VWAP']),1000);
assert.equal(capitalPoll('SH.600519','240m',['CLASSIFIED_VWAP']),30000);
