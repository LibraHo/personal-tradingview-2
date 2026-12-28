'use strict';
const $ = selector => document.querySelector(selector);
const $$ = selector => Array.from(document.querySelectorAll(selector));
const offline = location.protocol === 'file:';
const apiRoot='';
const el = (tag, cls, text) => {
  const item = document.createElement(tag);
  if (cls) item.className = cls;
  if (text !== undefined) item.textContent = text;
  return item;
};
function button(cls, label, click) {
  const b = el('button', cls, label);
  b.type = 'button';
  b.onclick = click;
  return b;
}
function icon(name) {
  const i = el('i');
  i.dataset.icon = name;
  i.innerHTML = icons[name];
  return i;
}
function link(text, url, cls='') {
  const a = el('a',cls,text);
  a.href = url;
  a.rel='noopener noreferrer';
  a.target='_blank';
  return a;
}
const day = s => s ? s.slice(5).replace('-','/') : '—';
const number = n => Number.isFinite(n) ? n.toFixed(2) : '—';
const signed = n => Number.isFinite(n) ? (n>0?'+':'') + number(n) : '—';
const change = q => q?.prev_close_price>0 && q.last_price!=null ? 100*(q.last_price/q.prev_close_price-1) : null;
const direction = n => n>0?'up':n<0?'down':'';
const groupLabel = g => g.name.replace(/^A股\s*[|｜]\s*/,'');
const toneStyle = {'偏利多':'up','偏利空':'down','多空并存':'gold','待确认':'','中性':''};
const kindLabel = {NEWS:'新闻',NOTICE:'公告',EARNINGS:'财报',RATING:'评级'};
const sessionLabel = {AFTER:'盘后',BEFORE:'盘前',REGULAR:'盘中',DATE:'仅日期'};
const state = {page:location.pathname==='/news/desk'||location.hash==='#desk'?'desk':location.pathname==='/news'?'news':'chart',group:0,symbol:'',
  scope:'group',type:'ALL',horizon:5,visible:true,article:null,event:null,limit:55,lookup:null};
let data, members, bySymbol, activeBars=[], activeEvents=[], geometry;
const mobile = () => window.matchMedia('(max-width:760px)').matches;
const group = () => data.groups[state.group];
const prices = code => data.bars[code] || [];
const symbolEvents = code => bySymbol.get(code)||[];
const important = code => symbolEvents(code).filter(e=>e.important);
const onChart = e => !!e?.anchor && prices(e.symbol).some(row=>row[0]===e.anchor);
function tag(text, cls='') { return el('span','tag '+cls,text); }
function notice(text) { return el('div','empty',text); }
function setSelected(control, on) {
  control.classList.toggle('on',on);
  control.setAttribute('aria-pressed',String(on));
}
function firstEvent(code) {
  const items = important(code);
  return items.find(e => e.kind==='EARNINGS' && e.moves['5'] && e.interpretation)
    || items.find(e=>e.moves['5'] && e.interpretation)
    || items.find(e=>e.moves['5']) || items[0] || null;
}

function renderStocks() {
  const stockList=$('#stocks');
  const q=$('#searchStock').value.trim().toLowerCase();
  const symbols=q ? [...members].filter(c=>(data.names[c]+c).toLowerCase().includes(q)) : group().symbols;
  stockList.replaceChildren();
  for (const code of symbols) {
    const quote=data.quotes[code];
    const rate=change(quote);
    const node=button('stock','',()=>{
      state.symbol=code;
      state.lookup=null;
      state.event=firstEvent(code);
      if(state.page==='news') {
        state.scope='stock';
        state.type='ALL';
        $('#searchNews').value='';
        $('#onlyImportant').checked=false;
        renderFeed(true);
      } else renderChart();
      renderStocks();
    });
    if(code===state.symbol && (state.page==='chart'||state.scope==='stock')) node.classList.add('on');
    const title=el('div');
    title.append(el('b','',data.names[code]||code),el('span','stock-code',code));
    node.append(title,el('span',direction(rate),number(quote?.last_price)),
      el('span',direction(rate),rate===null?'—':signed(rate)+'%'));
    stockList.append(node);
  }
  if (!symbols.length) stockList.append(notice(q?'没有匹配的自选股':'这个分组暂时为空'));
  if (state.page==='chart' && !q) stockList.querySelector('.on')?.scrollIntoView({block:'nearest'});
}
function changeGroup(value) {
  state.lookup=null;
  state.group=Number(value);
  $('#searchStock').value='';
  $('#group').value=value;
  $('#mobileGroup').value=value;
  $('#stocks').scrollTop=0;
  state.scope='group';
  if (!group().symbols.includes(state.symbol) && group().symbols.length) {
    state.symbol=group().symbols[0];
    state.event=firstEvent(state.symbol);
  }
  renderStocks();
  if (state.page==='chart') renderChart();
  else renderFeed(true);
}
function go(page,log=true) {
  state.page=page;
  const path=page==='news'?'/news':'/news/'+page;
  if(log && location.pathname!==path)history.pushState({},'',path);
  $('main').classList.toggle('deskOpen',page==='desk');
  $('#deskPage').hidden=page!=='desk';
  $('#newsPage').hidden=page!=='news';
  $('#chartPage').hidden=page!=='chart';
  for (const b of $$('[data-page]')) setSelected(b,b.dataset.page===page);
  if(page==='desk'){
    if(!$('#deskArticles').childElementCount)renderDesk();
    return;
  }
  if(page==='chart') renderChart();
  else renderFeed(true);
  renderStocks();
}
function showChart(e) {
  state.symbol=e.symbol;
  state.lookup=null;
  state.event=e;
  state.visible=true;
  go('chart');
  $('#chartLayout').scrollTop=0;
}
function selectedEvent(e) {
  if (state.lookup!==e.anchor) state.lookup=null;
  state.event=e;
  state.visible=true;
  renderChart();
  if(mobile()) $('#eventReader').scrollIntoView({block:'nearest'});
}
function dateLabel(e) {
  return day(e.day)+' · '+(sessionLabel[e.session]||'仅日期');
}
const newsTone=e=>e.insights?.[0]?.result?.tone || e.interpretation?.result?.tone;
function eventMeta(e) {
  const bar=el('div','meta');
  bar.append(tag(e.topic,e.topic==='风险'?'gold':'blue'),el('span','',dateLabel(e)));
  if(newsTone(e)) bar.append(tag(newsTone(e),toneStyle[newsTone(e)]));
  return bar;
}
function reaction(e) {
  const outer=el('div','reaction');
  const top=el('div','reactionTop');
  const controls=el('div','ranges');
  top.append(el('b','','事件后表现'),controls);
  outer.append(top);
  for(const n of [1,3,5]) {
    const b=button(n===state.horizon?'selected':'',n===1?'首日':n+' 日',()=>{
      state.horizon=n;
      outer.replaceWith(reaction(e));
      if(state.page==='chart') paint();
    });
    b.setAttribute('aria-pressed',String(n===state.horizon));
    controls.append(b);
  }
  const m=e.moves[String(state.horizon)];
  if(!m) {
    const bars=prices(e.symbol);
    const early=bars.length && (e.base||e.day)<bars[0][0];
    const pos=bars.findIndex(b=>b[0]===e.base);
    const reason=!bars.length?'暂无日线数据。':early?'当前日线从 '+bars[0][0]+' 开始，尚未覆盖本次事件。':
      e.day>data.as_of.slice(0,10)?'待披露。':
      pos<0 && e.anchor?'缺少对应的交易日收盘价。':
      '等待完整的 '+state.horizon+' 个交易日收盘数据。';
    outer.append(el('p','',reason));
    return outer;
  }
  const stats=el('div','rates');
  for(const [label,n,suffix] of [['个股',m.stock,'%'],['上证指数',m.index,'%'],['相对涨跌',m.excess,'']]) {
    const metric=el('div');
    metric.append(el('small','',label),el('strong',direction(n),signed(n)+suffix));
    stats.append(metric);
  }
  outer.append(stats,el('div','basis',day(m.from)+' 收盘至 '+day(m.to)+' 收盘 · 相对涨跌单位为百分点'));
  return outer;
}

function story(e, full=false) {
  if(!e) return notice('所选范围内暂无事件');
  const box=el('div','story');
  if(full) {
    const row=el('div','symbolRow');
    const back=button('back','返回',()=>$(state.page==='desk'?'#deskLayout':'#newsLayout').classList.remove('reading'));
    back.prepend(icon('ChevronLeft'));
    const name=el('b','',e.name);
    const open=button('','查看 K 线',()=>showChart(e));
    open.prepend(icon('ChartCandlestick'));
    row.append(back,name,el('span','',e.symbol),open);
    box.append(row);
  }
  box.append(eventMeta(e),el('h2','',e.title));
  const line=el('div','story-line');
  const info=[e.relation];
  if(e.anchor) info.push((onChart(e)?'图上标记 ':'对应交易日 ')+day(e.anchor));
  if(e.links.length>1) info.push('合并 '+e.links.length+' 条原文');
  line.textContent=info.join(' · ');
  box.append(line);
  if(e.financials) {
    const f=e.financials;
    const finance=el('div','financial');
    const fmt=(value,unit)=>typeof value==='number'?number(value/unit):'—';
    for (const cells of [['财报指标','实际','预期'],['每股收益（元）',fmt(f.eps_actual,1),fmt(f.eps_predict,1)],['营收（亿元）',fmt(f.revenue_actual,1e8),fmt(f.revenue_predict,1e8)]]){
      const row=el('div');
      for (const text of cells) row.append(el('span','',text));
      finance.append(row);
    }
    box.append(finance);
  }
  if(e.insights?.length) {
    for(const ai of e.insights)box.append(analysisCard(e,ai,full));
  }else if(e.interpretation){
    box.append(analysisCard(e,e.interpretation,full));
  }else if(!offline&&(e.links.length||e.financials)){
    box.append(singleReview(e));
  }else if(full){
    box.append(el('p','',e.kind==='EARNINGS'?'财报数据取自 OpenD 财报日历，空值表示暂未提供。':'暂未生成解读，可继续核对下方原文。'));
  }
  if(full && e.links.length) {
    const links=el('div','sources');
    links.append(el('h3','',e.links.length>1?'相关报道 · '+e.links.length:'原文'));
    for (const item of e.links) {
      const anchor=link(item.source+'  ·  '+item.title,item.url);
      anchor.append(icon('ExternalLink'));
      links.append(anchor);
    }
    box.append(links);
  }
  if(!full && e.links.length){
    const links=el('div','source-links');
    const anchor=link(e.links[0].source+' · 原文',e.links[0].url);
    anchor.append(icon('ExternalLink'));links.append(anchor);box.append(links);
  }
  box.append(reaction(e));
  return box;
}
function renderFeed(reset=false) {
  const term=$('#searchNews').value.trim().toLowerCase();
  const scope=state.scope;
  const range=$('#range').value;
  const now=data.as_of.slice(0,10);
  const since=range==='all'?'':new Date(Date.parse(now)-(Number(range)-1)*86400000).toISOString().slice(0,10);
  const pool=scope==='stock'?new Set([state.symbol]):scope==='group'?new Set(group().symbols):members;
  const filtered=data.events.filter(e=>pool.has(e.symbol)
    && (!since || (e.day>=since && e.day<=now))
    && (!$('#onlyImportant').checked || e.important)
    && (state.type==='ALL' || e.kind===state.type || (state.type==='RISK'&&e.topic==='风险'))
    && (!term || (e.name+e.title+e.symbol).toLowerCase().includes(term)));
  for (const b of $$('[data-type]')) setSelected(b,b.dataset.type===state.type);
  for (const b of $$('[data-scope]')) setSelected(b,b.dataset.scope===scope);
  const mark=scope==='stock'?data.names[state.symbol]:scope==='group'?groupLabel(group()):'全部自选';
  const todayCount=filtered.filter(e=>e.day===now).length;
  $('#coverage').textContent=mark+' · '+new Set(filtered.map(e=>e.symbol)).size+' / '+pool.size+' 个标的 · '+filtered.length+' 条'+(todayCount&&range!=='1'?' · '+day(now)+' 新增 '+todayCount+' 条':'');
  if(reset) {
    state.limit=55;
    $('#articles').scrollTop=0;
    $('#newsLayout').classList.remove('reading');
  }
  if(reset || !filtered.includes(state.article)) state.article=filtered[0]||null;
  const list=$('#articles');
  list.replaceChildren();
  if(!filtered.length) list.append(notice('没有符合条件的新闻，可切换分组或取消“只看重要”'));
  let date='';
  for(const e of filtered.slice(0,state.limit)) {
    if(date!==e.day){
      date=e.day;
      const row=el('div','feedDay');
      const count=filtered.filter(v=>v.day===date).length;
      row.append(el('b','',date.replaceAll('-',' / ')),el('span','',count+' 条'));
      list.append(row);
    }
    const item=button('article','',()=>{
      state.article=e;
      for(const article of $$('.article')) article.classList.toggle('active',article===item);
      $('#reader').replaceChildren(story(e,true));
      $('#reader').scrollTop=0;
      $('#newsLayout').classList.add('reading');
    });
    item.classList.toggle('active',state.article===e);
    const top=el('div','article-top');
    top.append(el('b','',e.name),el('span','',e.topic),el('span','',e.links[0]?.source||'OpenD'));
    if(e.links.length>1)top.append(el('span','',e.links.length+' 条原文'));
    if(newsTone(e))top.append(tag(newsTone(e),toneStyle[newsTone(e)]));
    else if(e.topic==='风险')top.append(tag('风险','gold'));
    item.append(top,el('div','title',e.title));
    list.append(item);
  }
  if(filtered.length>state.limit) list.append(button('more','加载更多',()=>{state.limit+=55;renderFeed()}));
  $('#reader').replaceChildren(story(state.article,true));
  $('#reader').scrollTop=0;
}

function setReadout(row) {
  const output=$('#readout');
  output.replaceChildren();
  if(!row) return;
  output.append(el('span','',row[0]));
  const cls=direction(row[4]-row[1]);
  ['开','高','低','收'].forEach((label,i)=>output.append(el('span',cls,label+' '+number(row[i+1]))));
  output.append(el('span','',row[5]===null?'成交量 —':'成交 '+number(row[5]/1e4)+' 万'));
}
function renderChart(){
  const code=state.symbol;
  const name=data.names[code]||code;
  const quote=data.quotes[code];
  const rate=change(quote);
  const plot=$('#quote');
  const info=el('div');
  const symbol=el('div','symbolRow');
  symbol.append(el('b','',name),el('span','',code));
  info.append(symbol,el('span','muted','沪深 A 股 · 日线 · 前复权'));
  const price=el('div','priceTitle');
  price.append(el('strong',direction(rate),number(quote?.last_price)),el('span',direction(rate),rate==null?'—':signed(rate)+'%'),
    el('small','',quote?.update_time?.slice(5,16)||'暂无报价'));
  plot.replaceChildren(info,price);
  activeBars=prices(code);
  activeEvents=important(code).filter(e=>e.anchor && activeBars.some(r=>r[0]===e.anchor));
  if(state.event && !activeEvents.includes(state.event) && activeBars.some(r=>r[0]===state.event.anchor)) activeEvents.unshift(state.event);
  $('#chartLayout').classList.toggle('closed',!state.visible);
  setSelected($('#eventSwitch'),state.visible);
  const inDay=state.lookup?symbolEvents(code).filter(e=>e.anchor===state.lookup):null;
  const otherReports=important(code).filter(e=>!activeEvents.includes(e));
  const shown=inDay || [...activeEvents,...otherReports].sort((a,b)=>b.day.localeCompare(a.day));
  $('#eventReader').replaceChildren(state.lookup && !state.event?notice(day(state.lookup)+' 当日没有匹配的资讯。可点其他日线或返回全部事件。'):story(state.event));
  $('#eventReader').scrollTop=0;
  $('#timelineTitle').textContent=state.lookup?day(state.lookup)+' 交易日资讯':'事件时间线';
  $('#clearDay').hidden=!state.lookup;
  $('#timelineCount').textContent=shown.length+' 条';
  const timeline=$('#timeline');
  timeline.replaceChildren();
  for(const e of shown) {
    const row=button('time-item','',()=>selectedEvent(e));
    row.classList.toggle('active',e===state.event);
    row.append(eventMeta(e),el('div','title',e.title));
    if (!onChart(e))row.append(el('span','basis',e.day>data.as_of.slice(0,10)?'待披露':'该日超出日线范围'));
    timeline.append(row);
  }
  if(!shown.length && !state.lookup)timeline.append(notice('当前 K 线范围没有重要事件'));
  const foot=$('#plotFoot');
  foot.replaceChildren(el('span','',activeBars.length+' 根日线 · OpenD 快照'),
    el('span','',state.visible?'点击日线查新闻 · 阴影为观察期':'重要事件已关闭'));
  setReadout(activeBars.find(r=>r[0]===state.lookup)||activeBars.at(-1));
  paint();
}
function paint(){
  if(state.page!=='chart') return;
  const box=$('#canvasBox');
  const w=box.clientWidth,h=box.clientHeight;
  const canvas=$('canvas');
  const pins=$('#pins');
  pins.replaceChildren();
  if(!w || !h) return;
  const scale=window.devicePixelRatio||1;
  canvas.width=Math.round(w*scale);
  canvas.height=Math.round(h*scale);
  const c=canvas.getContext('2d');
  c.scale(scale,scale);
  const style=getComputedStyle(document.documentElement);
  const color=key=>style.getPropertyValue('--'+key).trim();
  const bars=activeBars;
  if(!bars.length) {geometry=null;return;}
  const left=10,right=w-68,top=18,bottom=h*.67;
  const low=Math.min(...bars.map(r=>r[3])),high=Math.max(...bars.map(r=>r[2]));
  const gap=Math.max((high-low)*.05,.05);
  const width=(right-left)/bars.length;
  const x=i=>left+(i+.5)*width;
  const y=p=>top+(high+gap-p)/(high-low+2*gap)*(bottom-top);
  geometry={left,width};
  c.font='12px system-ui';
  c.textBaseline='middle';
  c.fillStyle=color('grid');
  const ticks=w<500?4:7;
  for(let tick=0;tick<=ticks;tick++){
    const price=low+(high-low)*tick/ticks;
    c.fillStyle=color('grid');c.fillRect(left,y(price),right-left,1);
    c.fillStyle=color('quiet');c.fillText(number(price),right+7,y(price));
  }
  const selected=state.visible?state.event:null;
  const idx=d=>bars.findIndex(r=>r[0]===d);
  const focusDate=state.visible && (state.lookup||selected?.anchor);
  const n=w<500?4:7;
  for(let t=0;t<n;t++){
    const i=Math.round((bars.length-1)*(t+.35)/n);
    c.fillStyle=color('grid');c.fillRect(x(i),top,1,h-top-26);
    if(focusDate && idx(focusDate)>=0 && Math.abs(x(i)-x(idx(focusDate)))<58)continue;
    c.fillStyle=color('quiet');c.textAlign='center';c.fillText(day(bars[i][0]),x(i),h-12);
  }
  c.textAlign='left';
  const m=selected?.moves[String(state.horizon)];
  if(focusDate && idx(focusDate)>=0) {
    const px=x(idx(focusDate));
    const center=Math.max(29,Math.min(right-24,px));
    if(!m)c.fillStyle=color('shade');
    if(!m)c.fillRect(px-width/2,top,width,h-top-27);
    c.fillStyle=color('active');c.fillRect(center-25,h-23,50,22);
    c.fillStyle=color('blue');c.textAlign='center';c.fillText(day(focusDate),center,h-12);
    c.textAlign='left';
  }
  if(m && idx(m.from)>=0 && idx(m.to)>idx(m.from)){
    c.fillStyle=color('shade');
    c.fillRect(x(idx(m.from))+.5*width,top,width*(idx(m.to)-idx(m.from)),h-27-top);
  }
  const volumeTop=h*.79,volumeBottom=h-28;
  const maxVolume=Math.max(1,...bars.map(r=>r[5]||0));
  c.fillStyle=color('grid');c.fillRect(0,volumeTop-3,w,1);
  c.fillStyle=color('quiet');c.fillText('成交量',left,volumeTop+10);
  const volumeHeight=Math.max(12,volumeBottom-volumeTop-22);
  bars.forEach((r,i)=>{
    const [,open,hi,lo,close,vol]=r;
    const bw=Math.max(1.5,Math.min(width*.69,14));
    c.fillStyle=color(close>=open?'up':'down');
    c.fillRect(x(i)-.5,y(hi),1,y(lo)-y(hi));
    c.fillRect(x(i)-bw/2,y(Math.max(open,close)),bw,Math.max(1.3,Math.abs(y(close)-y(open))));
    const v=volumeHeight*(vol||0)/maxVolume;
    c.globalAlpha=.7;
    c.fillRect(x(i)-bw/2,volumeBottom-v,bw,v);
    c.globalAlpha=1;
  });
  const last=bars.at(-1);
  const py=y(last[4]);
  const lastColor=last[4]>=last[1]?'up':'down';
  c.fillStyle=color(lastColor);
  c.globalAlpha=.65;
  for(let i=left;i<right;i+=5)c.fillRect(i,py,2,1);
  c.globalAlpha=1;
  c.fillRect(right,py-10,66,20);
  c.fillStyle=color('chart');
  c.font='600 12px system-ui';c.fillText(number(last[4]),right+5,py);
  if(!state.visible) return;
  const grouped=[];
  const byDate=[...activeEvents].sort((a,b)=>idx(a.anchor)-idx(b.anchor));
  for (const e of byDate) {
    const px=x(idx(e.anchor));
    const prev=grouped.at(-1);
    if(prev && px-prev.start<32) prev.items.push(e);
    else grouped.push({start:px,items:[e]});
  }
  for(const cluster of grouped){
    const e=cluster.items.includes(selected)?selected:cluster.items[0];
    const index=idx(e.anchor);
    const px=x(index);
    const active=e===selected;
    const markerY=h*.728;
    const mark=({EARNINGS:'财',NOTICE:'公',NEWS:'新',RATING:'评'})[e.kind];
    const name=cluster.items.length>1?mark+'·'+cluster.items.length:mark;
    const b=button('pin'+(active?' on':'')+(e.topic==='风险'?' risk':''),name,()=>{
      const position=cluster.items.indexOf(state.event);
      selectedEvent(cluster.items[(position+1)%cluster.items.length]);
    });
    b.setAttribute('aria-label',cluster.items.map(a=>a.day+' '+a.title).join(' / '));
    b.title=b.getAttribute('aria-label');
    b.style.left=Math.max(18,Math.min(right-8,cluster.start))+'px';
    b.style.top=markerY+'px';
    pins.append(b);
    c.strokeStyle=color(active?'blue':'quiet');
    c.lineWidth=active?1.5:.8;
    c.setLineDash(active?[]:[2,4]);
    const tip=y(bars[index][3])+4;
    c.beginPath();c.moveTo(px,tip);c.lineTo(px,markerY-16);c.lineTo(parseFloat(b.style.left),markerY);c.stroke();
    if(active){
      c.fillStyle=color('blue');c.beginPath();c.arc(px,tip,3,0,Math.PI*2);c.fill();
    }
  }
}
function wire(){
  for(const i of $$('i[data-icon]'))i.innerHTML=icons[i.dataset.icon];
  $('#mode').textContent='沪深 A 股';
  $('#sampleDate').textContent=(data.quote_time||data.as_of).slice(5,16).replace('T',' ');
  for (const g of data.groups) {
    const o=new Option(groupLabel(g)+'  ·  '+g.symbols.length,String(data.groups.indexOf(g)));
    $('#group').add(o);
  }
  const select=$('#group');
  const mobileSelect=select.cloneNode(true);
  mobileSelect.id='mobileGroup';
  mobileSelect.setAttribute('aria-label','新闻分组');
  $('#scope').append(mobileSelect);
  mobileSelect.onchange=select.onchange=e=>changeGroup(e.target.value);
  for(const b of $$('[data-page]'))b.onclick=()=>go(b.dataset.page);
  for(const b of $$('[data-type]'))b.onclick=()=>{state.type=b.dataset.type;renderFeed(true)};
  for(const b of $$('[data-scope]'))b.onclick=()=>{
    state.scope=b.dataset.scope;renderFeed(true);renderStocks();
  };
  $('#searchStock').oninput=renderStocks;
  $('#searchNews').oninput=$('#onlyImportant').onchange=$('#range').onchange=()=>renderFeed(true);
  $('#clearDay').onclick=()=>{state.lookup=null;state.event=state.event||firstEvent(state.symbol);renderChart()};
  $('#eventSwitch').onclick=$('#close').onclick=()=>{state.visible=!state.visible;renderChart()};
  $('#chartAnalysis').onclick=()=>{
    if(!state.visible){state.visible=true;renderChart()}
    const target=$('#eventReader .liveAnalysis')||$('#eventReader .singleReview button')||$('#eventReader .ai')||$('#eventReader');
    if(target.tagName!=='BUTTON')target.setAttribute('tabindex','-1');
    target.focus({preventScroll:true});
    target.scrollIntoView({block:'nearest'});
    target.classList.remove('highlightAI');
    requestAnimationFrame(()=>target.classList.add('highlightAI'));
  };
  $('#allNews').onclick=()=>{
    $('#range').value='all';
    state.scope='stock';state.type='ALL';$('#searchNews').value='';$('#onlyImportant').checked=false;go('news');
  };
  $('#theme').onclick=()=>{
    const dark=document.documentElement.dataset.theme==='dark';
    document.documentElement.dataset.theme=dark?'light':'dark';
    $('#theme').replaceChildren(icon(dark?'Moon':'Sun'));
    paint();
  };
  $('#api').onclick=()=>{
    const examples=$('#examples');
    const s=state.page==='desk' && desk.selected?desk.selected.symbol:state.page==='news' && state.article?state.article.symbol:state.symbol;
    examples.replaceChildren(el('p','', '外部程序用 /api/v1/news 和读取令牌，计划与复核结果需要 review:read。快照时间 '+data.as_of.slice(0,19).replace('T',' ')+'（北京时间）。'));
    for(const [label,url] of [
      ['执行中计划近 7 天','news/plans?days=7'],['计划快讯含草稿','news/plans?days=7&drafts=true'],
      ['采集监控','news/health'],['计划复核规则','news/checks'],
        ['AI 新闻解读','news/interpretations'],['个股 AI 解读','news/interpretations?symbol='+s],
      ['AI 复核结果','news/analysis'],['个股 AI 复核','news/analysis?symbol='+s],['AI 运行状态','news/analysis/status'],
      ['自选分组','news/groups'],['全部自选','news/watchlist?important=true'],
      ['当前分组','news/watchlist?group='+encodeURIComponent(group().name)],
      ['个股事件与涨跌','news/events?symbol='+s],['财报日历','news/calendar?symbol='+s],
      ['按交易日查新闻','news/events?symbol='+s+'&anchor='+((state.page==='chart'?state.lookup||state.event?.anchor:state.article?.anchor)||data.as_of.slice(0,10))],
      ['新闻搜索','news?q='+encodeURIComponent(data.names[s])],['日 K 线','bars?symbol='+s+'&period=1d'],
      ['行情快照','quotes?symbols='+s],['直查 OpenD 新闻','news/live?symbol='+s+'&type=NEWS'],
      ['直查 OpenD 行情','quotes/live?symbol='+s],
      ['采集状态','news/status']]){
      const path='/api/'+(url.startsWith('news')?'':'news/')+url;
      examples.append(link(label+'   '+decodeURIComponent(path),apiRoot+path));
    }
    $('#endpoints').showModal();
  };
  $('#dismiss').onclick=()=>$('#endpoints').close();
  const plot=$('#canvasBox');
  function hover(event) {
    if(!geometry||!activeBars.length) return;
    const px=event.clientX-plot.getBoundingClientRect().left;
    const pos=Math.max(0,Math.min(activeBars.length-1,Math.floor((px-geometry.left)/geometry.width)));
    $('#hair').style.cssText='display:block;left:'+(geometry.left+(pos+.5)*geometry.width)+'px';
    setReadout(activeBars[pos]);
  }
  plot.onpointermove=hover;
  plot.onclick=event=>{
    if(event.target.tagName!=='CANVAS' || !geometry || !state.visible) return;
    const px=event.clientX-plot.getBoundingClientRect().left;
    const pos=Math.floor((px-geometry.left)/geometry.width);
    if(!activeBars[pos])return;
    state.lookup=activeBars[pos][0];
    state.event=symbolEvents(state.symbol).find(e=>e.anchor===state.lookup)||null;
    $('#timeline').scrollTop=0;
    $('#hair').style.display='none';
    renderChart();
    setReadout(activeBars[pos]);
    if(mobile())$('#eventReader').scrollIntoView({block:'nearest'});
  };
  plot.onpointerleave=()=>{$('#hair').style.display='none';setReadout(activeBars.find(r=>r[0]===state.lookup)||activeBars.at(-1))};
  new ResizeObserver(paint).observe(plot);
}
async function boot() {
  data=JSON.parse($('#data').textContent);
  if(!data) {
    const res=await fetch('/api/news/snapshot');
    if(!res.ok)throw Error('API '+res.status);
    data=await res.json();
  }
  members=new Set(data.groups.flatMap(g=>g.symbols));
  bySymbol=new Map();
  for(const event of data.events) {
    if(!bySymbol.has(event.symbol))bySymbol.set(event.symbol,[]);
    bySymbol.get(event.symbol).push(event);
  }
  const query=new URLSearchParams(location.search);
  const code=query.get('symbol');
  state.symbol=code && Object.hasOwn(data.names,code)?code:[...members][0]||'SH.000001';
  if(code===state.symbol && state.page==='news')state.scope='stock';
  const selected=symbolEvents(state.symbol).find(e=>e.day===query.get('day') && e.title===query.get('title'));
  state.event=selected||firstEvent(state.symbol);
  wire();
  if(typeof wireDesk==='function' && data.desk)wireDesk();
  else $('[data-page=desk]').hidden=true;
  window.addEventListener('popstate',()=>go(location.pathname==='/news/desk'?'desk':location.pathname==='/news'?'news':'chart',false));
  go(state.page,false);
  if(typeof wireHealth==='function')wireHealth();
  if(typeof wireReviews==='function')wireReviews();
}
window.addEventListener('DOMContentLoaded',()=>boot().catch(error=>{console.error(error);$('main').replaceChildren(notice('读取新闻快照失败，请检查服务。'))}));
