import assert from 'node:assert/strict';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';
const {defaultCandleAppearance,normalizeCandleAppearance,candleStyle}=await loadTS('candleAppearance');
const {candleColor,volumePalette}=await loadTS('histogramColors');
const candleBodyColor=(open,close,a)=>candleColor(candleStyle(a).fill,{open,close});
const candleSeriesOptions=a=>candleStyle(a).options;
const us=defaultCandleAppearance('US'),cn=defaultCandleAppearance('CN');
assert.equal(us.upColor,cn.downColor);assert.equal(us.downColor,cn.upColor);
assert.equal(normalizeCandleAppearance({upColor:'bad',style:'unknown'},'CN').upColor,cn.upColor);
assert.equal(normalizeCandleAppearance({showWicks:'false'},'US').showWicks,true);
assert.equal(candleBodyColor(10,11,{...us,style:'hollow-up'}),'transparent');
assert.equal(candleBodyColor(10,9,{...us,style:'hollow-up'}),us.downColor);
assert.equal(candleBodyColor(10,9,{...cn,style:'hollow'}),'transparent');
assert.equal(candleSeriesOptions({...cn,style:'hollow',showBorders:false}).borderVisible,true);
assert.equal(candleSeriesOptions({...us,showWicks:false}).wickVisible,false);
assert.equal(volumePalette(cn)[0],cn.upColor);
assert.equal(volumePalette(cn,{volumeUp:'#112233'})[0],'#112233');
assert.equal(volumePalette(cn,{volumeUp:'invalid'})[0],cn.upColor);
assert.equal(normalizeCandleAppearance(JSON.parse(JSON.stringify({...cn,upColor:'#abcdef'})),'CN').upColor,'#abcdef');
console.log('Market palettes, style normalization, hollow bodies, wick/border options, volume overrides and reload persistence passed');

const reference=process.env.NAS_MARKET_V1_REFERENCE || process.env.NAS_MARKET_V1_TRADE_REFERENCE;
if (reference) {
 const old=await loadFrozenTS(reference,'candleAppearance');
 const {candleSettings}=await loadTS('candleSettingsModel');
 let count=0;
 for(const market of ['CN','US'])for(const style of ['solid','hollow','hollow-up'])
 for(const wicks of [true,false])for(const borders of [true,false]){
  const a={...old.defaultCandleAppearance(market),style,showWicks:wicks,showBorders:borders,upColor:'#aabbcc'};
  const v=candleSettings('view',market,a);
  assert.deepEqual(v.fill,[old.candleBodyColor(10,11,a),old.candleBodyColor(11,10,a)]);
  assert.equal(v.borders,old.candleSeriesOptions(a).borderVisible);
  assert.equal(v.wicks,old.candleSeriesOptions(a).wickVisible);
  assert.equal(JSON.stringify(candleSettings('restore',market,a)),JSON.stringify(old.defaultCandleAppearance(market)));
  count+=4;
 }
 console.log(count+' frozen V1 candle settings comparisons');
}
