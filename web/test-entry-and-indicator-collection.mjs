import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {marketEntry,secureEntryOrigin}=await loadTS('secureEntry');
const lan='https://192.168.1.5:8443',external='https://secure.example.test:9443';
for(const [source,authenticated,configured,expected] of [
 ['http://192.168.1.5:8088/',false,external,lan],
 ['http://nas.local:8088/',false,'','https://nas.local:8443'],
 ['http://[::1]:8088/',false,'','https://[::1]:8443'],
 ['http://market.example.test/',false,'','https://market.example.test'],
 ['https://market.example.test:10443/',false,'','https://market.example.test:10443'],
 ['https://market.example.test/',false,external,external],
 ['https://gateway.example.test:10443/chart',true,external,'https://gateway.example.test:10443'],
 ])assert.equal(secureEntryOrigin(source,authenticated,lan,configured),expected,source);

const tunnel='https://127.0.0.1:28443';
assert.equal(secureEntryOrigin('http://nas.local:28088/chart',false,tunnel),tunnel);
assert.equal(secureEntryOrigin('http://nas.local:8088/chart',false,tunnel),'https://nas.local:28443');
for(const path of ['/','/chart','/chart/','/chart//','/trade','/trade/','/trades']){
 for(const query of ['', 'intent=', 'view=api','settings=agents','settings=notifications','settings=connection',
  'settings=cache','settings=agents%00','settings=Agents','view=review','view=indicator-guide&intent=',
  'view=review&view=api','view=api&view=review','settings=%63ache']){
  for(const publicEntry of [true,false]){
   const q=new URLSearchParams(query),p=path.replace(/\/$/,'');
   const protectedLink=p==='/trade'||(p==='/chart'&&(q.has('intent')||q.get('view')==='api'||
    ['notifications','connection','agents','cache'].includes(q.get('settings'))));
   const expected=p==='/chart'&&!q.has('intent')&&q.get('view')==='api'?4:p==='/chart'&&publicEntry&&['cache','agents','notifications','connection'].includes(q.get('settings'))?0:q.get('view')==='indicator-guide'?1:publicEntry&&protectedLink?2:!publicEntry&&['/trade','/chart'].includes(p)?3:0;
   assert.equal(marketEntry(path,q,publicEntry),expected,[path,query,publicEntry].join(' '));
  }
 }
}
if(process.env.NAS_MARKET_V1_REFERENCE){
 const {readFileSync}=await import('node:fs'),ts=(await import('typescript')).default;
 const source=readFileSync(process.env.NAS_MARKET_V1_REFERENCE+'/web/src/secureEntry.ts','utf8');
 const js=ts.transpileModule(source,{compilerOptions:{module:ts.ModuleKind.ESNext}}).outputText;
 const {secureEntryOrigin:old}=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
 const evaluate=fn=>{try{return fn()}catch(e){return e.name}};
 for(const host of ['localhost','host.local','172.15.0.1','172.16.0.1','172.31.0.1','172.32.0.1','192.168.1.5','169.254.2.1','127.0.0.1',
  '10.8.9.1','[::1]','[fe80::1]','[febf::1]','[fec0::1]','[fd00::2]','[2001:db8::1]','example.test']){
  for(const protocol of ['http','https'])for(const port of ['','8088','9443'])for(const authenticated of [true,false]){
   for(const [local,pub] of [['',''],[lan,external],['broken',external],[lan,'broken']]){
    const args=[protocol+'://'+host+(port?':'+port:'')+'/chart?intent=abc',authenticated,local,pub];
    assert.equal(evaluate(()=>secureEntryOrigin(...args)),evaluate(()=>old(...args)),JSON.stringify(args));
   }
  }
 }
}

const {appendIndicator,distinctIndicators}=await loadTS('indicatorCollection');
const macd={id:'original',name:'MACD',params:'{"fast":12,"slow":26}',visible:true};
const saved={...macd,id:'repeat',pane:'separate',params:'{"slow":26,"fast":12}'};
const tuned={...macd,id:'tuned',params:'{"fast":8}'};
assert.deepEqual(distinctIndicators([macd,saved,tuned]),[macd,tuned]);
assert.deepEqual(appendIndicator([macd],saved),[macd]);
const formula={...macd,name:'CUSTOM',title:'均线差'};
assert.equal(appendIndicator([formula],{...formula,id:'another'}).length,1);
assert.equal(appendIndicator([formula],{...formula,title:'另一公式'}).length,2);
