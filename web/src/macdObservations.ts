// Fixed, aggregated observations only. No individual price histories.
const horizons=[1,3,5,10,20] as const;
type Result=[up:number,count:number,meanPercent:number]|null;
type Period='daily'|'halfHour';
type Study={label:string}&Record<Period,[Result,Result,Result,Result,Result]>;
const sample={
 bag:{label:'钱袋',
  daily:[[44,86,-0.09],[50,84,0.12],[44,83,0.49],[42,83,-0.12],[45,77,2.15]],
  halfHour:[[514,1023,0.04],[536,1023,0.11],[517,1023,0.11],[539,1023,0.14],[542,1022,0.18]]},
 lamp:{label:'钱袋 ＋ 同根黄灯',
  daily:[[36,72,-0.09],[41,70,0.09],[37,69,0.57],[34,69,-0.31],[36,63,1.84]],
  halfHour:[[370,737,0.03],[385,737,0.12],[379,737,0.14],[385,737,0.14],[382,736,0.13]]},
 rise3:{label:'钱袋 ＋ 量能连升 3 根',
  daily:[[27,50,-0.06],[28,48,-0.04],[24,48,0.3],[24,48,-0.13],[24,45,1.31]],
  halfHour:[[294,573,0.04],[305,573,0.15],[296,573,0.14],[302,573,0.12],[299,572,0.12]]},
 lit3:{label:'钱袋 ＋ 连亮 3 灯',
  daily:[[23,41,-0.02],[24,39,0.08],[21,39,0.7],[21,39,0.14],[20,36,1.48]],
  halfHour:[[206,412,0.04],[223,412,0.16],[218,412,0.16],[218,412,0.13],[219,411,0.14]]},
 lead:{label:'钱袋 ＋ 量能先拐头',
  daily:[[26,53,-0.19],[32,51,0.31],[33,50,0.71],[28,50,0.54],[29,49,1.72]],
  halfHour:[[329,634,0.03],[334,634,0.13],[327,634,0.17],[351,634,0.26],[336,633,0.24]]},
 lead3:{label:'钱袋 ＋ 先拐头 ＋ 连升 3 根',
  daily:[[18,34,-0.13],[21,32,0.21],[22,32,0.68],[18,32,0.84],[17,32,1.15]],
  halfHour:[[215,410,0.03],[215,410,0.15],[216,410,0.18],[223,410,0.23],[217,409,0.21]]},
 leadLamp:{label:'钱袋 ＋ 先拐头 ＋ 同根黄灯',
  daily:[[21,44,-0.18],[26,42,0.17],[27,41,0.57],[21,41,0.13],[22,40,0.66]],
  halfHour:[[243,473,0.01],[246,473,0.12],[240,473,0.18],[260,473,0.27],[244,472,0.24]]},
 leadLit:{label:'钱袋 ＋ 先拐头 ＋ 连亮 3 灯',
  daily:[[15,27,-0.04],[18,25,0.44],[19,25,1.23],[15,25,1.39],[14,25,1.32]],
  halfHour:[[153,296,0.01],[156,296,0.13],[157,296,0.16],[161,296,0.18],[157,295,0.18]]},
 div:{label:'钱袋 ＋ 底背离',
  daily:[[4,5,-0.16],[2,4,-1.45],[2,4,0.86],[4,4,4.5],[3,4,7.77]],
  halfHour:[[28,57,0.19],[32,57,0.32],[33,57,0.46],[31,57,0.34],[31,57,0.22]]},
 form:{label:'钱袋 ＋ 底部结构',
  daily:[[8,11,0.56],[8,10,1.33],[5,10,0.49],[5,10,-1.08],[5,8,-3.12]],
  halfHour:[[113,234,0.03],[119,234,0.18],[121,234,0.26],[117,234,0.12],[117,234,0.02]]},
 full:{label:'钱袋 ＋ 先拐头 ＋ 连升 ＋ 底背离',
  daily:[[3,3,0.25],[1,2,-1.37],[1,2,-0.55],[2,2,3.34],[1,2,5.2]],
  halfHour:[[9,19,0.05],[8,19,0.1],[8,19,0.29],[8,19,-0.08],[8,19,-0.57]]},
 smileBag:{label:'笑脸之后出钱袋',
  daily:[[20,32,0.21],[22,32,0.88],[18,32,0.92],[18,32,0.35],[18,29,2.41]],
  halfHour:[[216,418,0.1],[220,418,0.21],[212,418,0.18],[227,418,0.21],[211,418,0.23]]},
 chain:{label:'价跌量拐 → 连灯 → 笑脸 → 钱袋',
  daily:[null,null,null,null,null],
  halfHour:[[0,1,-1.11],[0,1,-1.01],[0,1,-0.97],[0,1,-1.02],[0,1,-0.63]]},
 ready:{label:'大周期数据充足的钱袋',
  daily:[[26,57,-0.2],[31,55,0.15],[31,54,0.77],[22,54,-0.67],[24,48,1.73]],
  halfHour:[[508,1011,0.04],[530,1011,0.12],[514,1011,0.12],[533,1011,0.15],[538,1010,0.18]]},
 up:{label:'钱袋 ＋ 大周期 DIF 上行',
  daily:[null,null,null,null,null],
  halfHour:[[237,471,0.09],[233,471,0.16],[228,471,0.12],[242,471,0.19],[227,470,0.08]]},
 above:{label:'钱袋 ＋ 大周期 DIF 为正',
  daily:[[15,39,-0.29],[24,39,0.22],[26,39,1.08],[18,39,0.14],[19,37,2.53]],
  halfHour:[[75,171,-0.03],[94,171,0.02],[85,171,0.05],[93,171,0.16],[88,170,0.24]]},
 smile:{label:'笑脸',
  daily:[[65,148,-0.27],[86,148,0.16],[84,148,0.08],[79,148,0.43],[85,147,0.95]],
  halfHour:[[687,1418,0],[706,1417,-0.02],[686,1417,-0.02],[747,1414,0.1],[739,1411,0.22]]},
 smileLit:{label:'笑脸 ＋ 同根黄灯',
  daily:[[34,80,-0.36],[48,80,0.37],[50,80,0.23],[45,80,0.54],[48,79,1.03]],
  halfHour:[[353,713,-0.01],[336,713,-0.05],[325,713,-0.04],[376,712,0.07],[383,711,0.17]]},
 smileLead:{label:'笑脸 ＋ 量能先拐头',
  daily:[[13,31,-0.24],[19,31,0.64],[18,31,0.35],[16,31,0.57],[20,30,1.98]],
  halfHour:[[107,218,0.04],[111,218,0.04],[104,218,-0.03],[128,218,0.15],[121,216,0.24]]},
} satisfies Record<string,Study>;

export function macdObservations(){
 const section=document.createElement('section');
 section.id='MACD-observations';
 section.className='macd-observations';
 section.setAttribute('aria-labelledby','macd-observations-title');
 section.innerHTML=`
  <a class="macd-jump" href="#MACD">返回图例 ↑</a>
  <h3 id="macd-observations-title">指标观察 · MACD</h3>
  <small>9 只 ETF · 2024-12-24 至 2026-12-22 · 固定历史样本</small>
  <p>钱袋标记零轴下的金叉。如果量能线先于 DIF 转升，钱袋出现后的上涨比例会更高吗？以下都与信号当根的收盘价比较。</p>
  <div role="group" class="macd-period" aria-label="K 线周期">
   <button type="button">日线</button><button type="button">30 分钟</button>
  </div>
  <div role="group" class="macd-horizon" aria-label="信号后第几根 K 线"></div>
  <p class="macd-finding" aria-live="polite"></p>
  <table aria-label="信号组合的历史表现">
   <thead><tr><th scope="col">组合</th><th scope="col">上涨 / 样本</th><th scope="col">上涨比例</th><th scope="col">平均涨跌</th></tr></thead>
   <tbody></tbody>
  </table>
  <button class="macd-more" type="button" aria-expanded="false">查看其余组合</button>
  <p>「先拐头」指截至信号当根的最近 10 根内，量能线转升时 DIF 还没上升，随后 DIF 也转升。「连升 3 根」只要求量能线每根高于前一根。「连亮 3 灯」要求每根升幅都超过 0.001。两项都算到钱袋当根。</p>
  <p class="macd-context"></p>
  <details><summary>样本、计算方法和其他组合规则</summary>
   <p>样本为 159558、510300、510500、159915、588000、SPY、QQQ、IWM 和 DIA 的前复权行情。参数为 12、26、9。数据来自 NAS Market 的 OpenD 行情缓存。切换图表标的或参数不会改变本表。</p>
   <p>信号后第 N 根收盘价严格高于信号当根才算上涨，平盘计入分母。日线按交易日计，30 分钟只数常规交易时段的 K 线，可跨午休或隔夜。缺少后续行情的信号不计入相应期限。平均涨跌按每次信号等权计算，未扣费用和滑点。同日信号和观察区间可能重叠。无样本表示无法估计上涨比例。</p>
   <p>30 分钟线共 45,240 根。以第 5 根为例，全部可比较的 K 线中有 23,290/45,195 次上涨（51.5%）。按信号所在周整组重抽 10,000 次，「钱袋 ＋ 先拐头 ＋ 连亮 3 灯」相对单看钱袋的上涨比例差，95% 区间约为 −3.8 至 +8.2 个百分点，包含零。</p>
   <p>单看 159558 的 30 分钟线，第 5 根时，钱袋有 40/85 次上涨，先拐头后出钱袋有 28/53 次，再要求连升 3 根有 19/33 次，改为连亮 3 灯只有 6/9 次。最后一组样本很少。</p>
   <p>底背离和底部结构只看最近 10 根内已经确认的标记，计入钱袋当根。「笑脸之后出钱袋」要求此前 9 根内有笑脸。单看笑脸的组合以笑脸当根为起点。</p>
   <p>日线的大周期取上周，30 分钟线取最近收完的 60 分钟线（连续两根 30 分钟线，按开盘时间对齐）。至少需要 26 根大周期 K 线。DIF 上行表示高于前一根，为正表示高于零轴。</p>
   <p>完整顺序要求最近 10 根内，价格收低、量能转升而 DIF 尚未上升。至少两根之后出现笑脸，笑脸当根及前两根均亮灯。随后出现钱袋，且量能转升后至钱袋期间 DIF 也曾转升。</p>
  </details>`;
 const group=section.querySelector('.macd-horizon')!,body=section.querySelector('tbody')!;
 const periods=section.querySelectorAll<HTMLButtonElement>('.macd-period button');
 const context=section.querySelector('.macd-context')!,finding=section.querySelector('.macd-finding')!;
 const more=section.querySelector<HTMLButtonElement>('.macd-more')!;
 let current=horizons.indexOf(5),period:Period='daily';
 periods.forEach((button,i)=>{
  button.onclick=()=>{period=i===0?'daily':'halfHour';render()};
 });
 const buttons=horizons.map((_,i)=>{
  const button=document.createElement('button');
  button.type='button';
  button.onclick=()=>{current=i;render()};
  group.append(button);
  return button;
 });
 function render(){
  const daily=period==='daily';
  periods.forEach((button,i)=>button.setAttribute('aria-pressed',String((i===0)===daily)));
  buttons.forEach((button,i)=>{
   button.textContent='第 '+horizons[i]+(daily?' 天':' 根');
   button.setAttribute('aria-pressed',String(current===i));
  });
  const expanded=more.getAttribute('aria-expanded')==='true';
  const proportion=([up,n]:NonNullable<Result>)=>(100*up/n).toFixed(1)+'%';
  const base=sample.bag[period][current]!,lead=sample.lead[period][current]!;
  finding.textContent='第 '+horizons[current]+(daily?' 个交易日':' 根 30 分钟线')+'，单看钱袋的上涨比例为 '+proportion(base)+'（'+base[0]+'/'+base[1]+'），量能先拐头再出钱袋为 '+proportion(lead)+'（'+lead[0]+'/'+lead[1]+'）。';
  context.textContent=daily
   ?'「钱袋 ＋ 先拐头 ＋ 连亮 3 灯」是追加比较的组合。第 5 天有 19 次上涨，但总共只有 25 次信号，分布在 22 个交易日。若从次日开盘价算起，上涨次数降至 18 次。样本较少，不能用历史比例预测下一次结果。'
   :'30 分钟线第 5 根，量能先拐头再连亮 3 灯的钱袋有 157/296 次上涨（53.0%），若从下一根开盘价起算为 155/296 次（52.4%）。相对单看钱袋，提升幅度小，尚无稳定优势。日线的 76.0% 不能直接套用。';
  body.replaceChildren();
  const rows=Object.values(sample);
  for(const item of expanded?rows:rows.slice(0,10)){
   const row=body.insertRow(),name=document.createElement('th'),r=item[period][current];
   name.scope='row';name.textContent=item.label;row.append(name);
   row.insertCell().textContent=r?r[0]+' / '+r[1]:'无样本';
   row.insertCell().textContent=r?proportion(r):'—';
   row.insertCell().textContent=r?(r[2]>0?'+':'')+r[2].toFixed(2)+'%':'—';
  }
  more.textContent=expanded?'收起其余组合':'查看其余组合';
 }
 more.onclick=()=>{
  const y=more.getBoundingClientRect().top;
  more.setAttribute('aria-expanded',String(more.getAttribute('aria-expanded')!=='true'));
  render();
  const article=section.closest('article');
  if(article&&more.getAttribute('aria-expanded')==='false')article.scrollTop+=more.getBoundingClientRect().top-y;
 };
 render();
 return section;
}
