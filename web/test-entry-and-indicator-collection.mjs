import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {secureEntryOrigin}=await loadTS('secureEntry');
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

const {appendIndicator,distinctIndicators}=await loadTS('indicatorCollection');
const macd={id:'original',name:'MACD',params:'{"fast":12,"slow":26}',visible:true};
const saved={...macd,id:'repeat',pane:'separate',params:'{"slow":26,"fast":12}'};
const tuned={...macd,id:'tuned',params:'{"fast":8}'};
assert.deepEqual(distinctIndicators([macd,saved,tuned]),[macd,tuned]);
assert.deepEqual(appendIndicator([macd],saved),[macd]);
const formula={...macd,name:'CUSTOM',title:'均线差'};
assert.equal(appendIndicator([formula],{...formula,id:'another'}).length,1);
assert.equal(appendIndicator([formula],{...formula,title:'另一公式'}).length,2);
