import {createChart,CandlestickSeries} from 'lightweight-charts';
import {addMainCandles} from '../src/mainCandleSeries';
import {bindViewportWheel,createViewport,indexAtX,timeAtX} from '../src/chartViewport';
import {loadEngine} from '../src/rustCandleChart';

export async function compareCharts() {
  const module=await loadEngine();
  const view={width:512,height:320,layout:{attributionLogo:false},timeScale:{timeVisible:true,secondsVisible:false}};
  const charts=[createChart(document.body.appendChild(document.createElement('div')),view),
                createChart(document.body.appendChild(document.createElement('div')),view)];
  const series=[charts[0].addSeries(CandlestickSeries),addMainCandles(charts[1],module,{})];
  const geometry=createViewport(module);
  let wheelCount=0;
  const unbind=bindViewportWheel(charts[1],geometry,()=>{wheelCount++});
  let times=[];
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
    const original=charts[0].timeScale(), migrated=charts[1].timeScale();
    for(let x=-15;x<=migrated.width()+15;x+=2.5) {
      if(original.coordinateToLogical(x)!==indexAtX(geometry,migrated,x) ||
         original.coordinateToTime(x)!==timeAtX(geometry,migrated,x,times)) {
        throw Error(name+' pointer hit differs at '+x);
      }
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
      times=[...rows.map(r=>r.time),blank.time];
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
      const before=charts[0].timeScale().getVisibleLogicalRange();
      for(const chart of charts) {
        const canvas=chart.chartElement().querySelectorAll('canvas')[1], box=canvas.getBoundingClientRect();
        canvas.dispatchEvent(new WheelEvent('wheel',{clientX:box.left+150,clientY:box.top+100,deltaY:-90,bubbles:true,cancelable:true}));
      }
      await check(step+' wheel anchor',rows[37]);
      const zoomed=charts[0].timeScale().getVisibleLogicalRange();
      if(!wheelCount || zoomed.to-zoomed.from >= before.to-before.from)throw Error('wheel did not zoom');
      for(const chart of charts) {
        const canvas=chart.chartElement().querySelectorAll('canvas')[1], box=canvas.getBoundingClientRect();
        for(const [deltaX,deltaY,deltaMode] of [[4,-3,1],[9,17,0],[-1,1,2],[-38,0,0]]) {
          canvas.dispatchEvent(new WheelEvent('wheel',{clientX:box.left+170,clientY:box.top+100,deltaX,deltaY,deltaMode,bubbles:true,cancelable:true}));
        }
      }
      await check(step+' trackpad burst',rows[37]);
      const preDrag=charts[0].timeScale().getVisibleLogicalRange();
      for(const chart of charts) {
        const canvas=chart.chartElement().querySelectorAll('canvas')[1], box=canvas.getBoundingClientRect();
        const mouse=(type,x)=>canvas.dispatchEvent(new MouseEvent(type,{bubbles:true,cancelable:true,button:0,buttons:type==='mouseup'?0:1,view:window,clientX:box.left+x,clientY:box.top+100}));
        mouse('mousedown',150);mouse('mousemove',165);mouse('mousemove',190);mouse('mousemove',210);mouse('mouseup',210);
      }
      charts.forEach(c=>c.clearCrosshairPosition());
      await check(step+' mouse drag',rows[37]);
      if(Math.abs(charts[0].timeScale().getVisibleLogicalRange().to-preDrag.to)<1)throw Error('drag did not pan');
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
  } finally {unbind();charts.forEach(c=>c.remove())}
}
