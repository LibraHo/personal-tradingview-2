// Offline interactive fixture. Run from web with node preview-enhanced-macd.mjs.
import {build} from 'esbuild';
import {execFileSync} from 'node:child_process';
const samples=JSON.parse(execFileSync('python',['-m','scripts.feature_samples'],{cwd:'..',encoding:'utf8'}));
import {writeFileSync,mkdirSync} from 'node:fs';
const result=await build({stdin:{resolveDir:process.cwd(),loader:'tsx',contents:`
import {createRoot} from 'react-dom/client';
import {useMemo,useState} from 'react';
import {MacdExample} from './previewMacdPanes';
import StructurePanel from './src/StructurePanel';
import IndustryLiquidity from './src/IndustryLiquidity';
import './src/market-analysis.css';
const sample=${JSON.stringify(samples)};
const originalFetch=window.fetch.bind(window);
window.fetch=(url,...rest)=>String(url).startsWith('/api/radar/heatmap?kind=liquidity')?
 Promise.resolve(Response.json(sample.industry)):originalFetch(url,...rest);
function Demo(){
  const mode='regular',[period,change]=useState(5);
  const bars=useMemo(()=>{
    const out=[];
    for(let day=-35;day<5;day++){
      const date=new Date(Date.UTC(2026,11,7+day));
      if([0,6].includes(date.getUTCDay()))continue;
      const start=mode==='regular'?570:mode==='extended'?240:0,stop=mode==='regular'?960:mode==='extended'?1200:1440;
      for(let m=start;m<stop;){
        const end=Math.min(m+period,[240,570,960,1200,1440].find(x=>x>m));
        const value=x=>{const i=(day*390+x-570)/5;return 508+(day===4&&x>=720?6:0)+(day===4&&x===720&&m<720?-6:0)+.012*i+2*Math.sin(i/11)+.76*Math.sin(i/2.6)+1.25*Math.cos(i/21)+.31*Math.sin(i*2.12)};
        const time=Date.UTC(2026,11,7+day,5,m)/1000,open=value(m),close=value(end);
        out.push({time,open,close,high:Math.max(open,close)+.08,low:Math.min(open,close)-.1,volume:1000,
          trade_date:date.toISOString().slice(0,10),session:'regular'});
        m=end;
      }
    }
    return out;
  },[period,mode]);
  return <main>
    <header><h1>NAS Market　<span>MACD 副图扩展</span></h1><label>US.DEMO　本周期 <select value={period} onChange={e=>change(Number(e.target.value))}>{[1,5,15,30,60].map(n=><option key={n} value={n}>{n} 分钟</option>)}</select></label></header>
    <p>预览已打开第二周期，正式设置默认关闭。主图保持原样，两个副图共用时间轴。以下均为模拟数据。</p>
    <MacdExample bars={bars} period={period}/>
    <section><h2>缠论与量价　·　美股模拟样本</h2><StructurePanel data={sample.chart} us={true}/></section>
    <section><h2>行业流动性　·　沪深 A 股模拟样本</h2><IndustryLiquidity market="CN" refresh={0}/></section>
  </main>
}
createRoot(document.getElementById('root')).render(<Demo/>);
`},jsx:'automatic',define:{'import.meta.env.DEV':'false','import.meta.env.PROD':'true','process.env.NODE_ENV':'"production"'},minify:true,bundle:true,format:'esm',
loader:{'.wasm':'dataurl'},write:false,outdir:'dist'});
const part=ext=>result.outputFiles.find(f=>f.path.endsWith(ext)).text;
mkdirSync('../docs/previews',{recursive:true});
writeFileSync('../docs/previews/MACD-preview.html','<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>MACD 副图扩展 · 模拟行情</title><style>body{background:#0b1220;color:#dae8fa;font:14px/1.6 system-ui}.example{display:grid;grid-template-columns:minmax(0,1fr) 265px;gap:16px}.example aside{border-radius:8px;background:#142236;padding:10px 14px}.example label{display:block;margin:6px 0}.example input,.example select{accent-color:#5eaef3;color-scheme:dark}.example input[type=number]{padding:6px}.example .parameter-grid{display:grid;gap:6px}.example small{color:#a3bad2}@media(max-width:840px){.example{grid-template-columns:minmax(0,1fr)}}main{max-width:1270px;margin:4vh auto;padding:0 16px}main header{display:flex;justify-content:space-between;align-items:center}main h1{font-size:22px}main h1 span,main p{color:#99afc9}main h2{font-size:17px}main>section{margin:16px 0;padding:12px 22px;background:#121f30;border-radius:12px}main button,main select{cursor:pointer;border-radius:6px;padding:8px;background:#223951;color:#cde6ff;border:1px solid #395571}main header button{background:#135a9b}main select{margin-right:12px}main table{margin-top:16px}main th,main td{border-bottom:1px solid #283950}'+part('.css')+'</style><div id="root"></div><script type="module">'+part('.js').replaceAll('</script','<\\/script')+'</script></html>');
