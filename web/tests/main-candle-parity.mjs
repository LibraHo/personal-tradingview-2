import {createChart,CandlestickSeries} from 'lightweight-charts';
import {addMainCandles} from '../src/mainCandleSeries';
import {loadEngine} from '../src/rustCandleChart';

export async function compareCharts() {
  const module=await loadEngine();
  const view={width:512,height:320,layout:{attributionLogo:false},timeScale:{timeVisible:true,secondsVisible:false}};
  const charts=[createChart(document.body.appendChild(document.createElement('div')),view),
                createChart(document.body.appendChild(document.createElement('div')),view)];
  const series=[charts[0].addSeries(CandlestickSeries),addMainCandles(charts[1],module,{})];
  let comparisons=0;
  async function check(name, row) {
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    const [a,b]=charts.map(c=>c.takeScreenshot(true,true));
    const pixels=c=>c.getContext('2d').getImageData(0,0,c.width,c.height).data;
    const lhs=pixels(a), rhs=pixels(b);
    let differing=0,ink=0;
    for(let i=0;i<lhs.length;i+=4) {
      if(lhs[i]!==rhs[i] || lhs[i+1]!==rhs[i+1] || lhs[i+2]!==rhs[i+2]) differing++;
      if(lhs[i]===69 && lhs[i+1]===202 && lhs[i+2]===166) ink++;
    }
    const coords=charts.map((c,i)=>[c.timeScale().timeToCoordinate(row.time),series[i].priceToCoordinate(row.close)]);
    if(differing || !ink || coords[0].some((n,i)=>n===null || n!==coords[1][i])) {
      throw Error(JSON.stringify({name,differing,ink,coords}));
    }
    comparisons++;
  }
  try {
    for(const step of [300,86400]) {
      const rows=Array.from({length:80},(_,i)=>{
        const open=100+Math.cos(i/6)*3, close=open+(i%3-1)*1.5;
        return {time:1704067200+i*step,open,close,high:Math.max(open,close)+.8,low:Math.min(open,close)-1.2,
                color:close>=open?'#45caa6':'#ed6b7d'};
      });
      const blank={time:rows.at(-1).time+step};
      series.forEach(s=>s.setData([...rows,blank]));
      charts.forEach(c=>c.timeScale().fitContent());
      for(const style of ['solid','border','hollow']) {
        for(const s of series) {
          s.applyOptions({borderVisible:style!=='solid',wickVisible:style!=='border',wickUpColor:'#45caa6',wickDownColor:'#cc6600'});
          s.setData([...rows.map((r,i)=>({...r,color:style==='hollow' && i%4===0?'transparent':r.color})),blank]);
        }
        await check(step+' '+style,rows[37]);
      }
      charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:16,to:53}));
      await check(step+' zoom',rows[37]);
      charts.forEach((c,i)=>c.setCrosshairPosition(rows[37].close,rows[37].time,series[i]));
      await check(step+' crosshair',rows[37]);
      charts.forEach(c=>c.clearCrosshairPosition());
      charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:-40,to:120}));
      await check(step+' narrow bars',rows[37]);
      const overlayOptions={lastValueVisible:false,priceLineVisible:false,autoscaleInfoProvider:()=>null};
      const overlays=[charts[0].addSeries(CandlestickSeries,overlayOptions),addMainCandles(charts[1],module,overlayOptions)];
      const signals=rows.map((r,i)=>i%8===0?{...r,color:'#af53ac',borderColor:'#cc4488',wickColor:'#336699'}:{time:r.time});
      overlays.forEach(s=>s.setData(signals));
      await check(step+' sparse indicator overlay',rows[37]);
      charts.forEach((c,i)=>c.removeSeries(overlays[i]));
      const next={...rows.at(-1),time:blank.time};
      series.forEach(s=>s.update(next));
      charts.forEach(c=>c.timeScale().scrollToPosition(0,false));
      await check(step+' append',next);
      series.forEach(s=>s.update({...next,close:next.open+0.125}));
      await check(step+' correction',next);
    }
    return comparisons;
  } finally {charts.forEach(c=>c.remove())}
}
