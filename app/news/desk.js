const desk={symbol:'',drafts:false,filter:'all',selected:null,plans:new Map(),items:[]};
const periodLabel=p=>({'1d':'日线','1w':'周线','1mo':'月线'}[p]||p.replace(/m$/,' 分钟'));
const planLabel=p=>(p.side==='BUY'?'买入':'卖出')+' · '+periodLabel(p.period);
const chinaDate=iso=>new Date(Date.parse(iso)+8*3600000).toISOString().slice(0,10);
const deskFilters={
  all:['全部',()=>true],
  review:['待复核',e=>needsReview(e)],
  important:['重要',e=>e.important],
  risk:['风险',e=>e.topic==='风险'],
  notice:['公告',e=>e.kind==='NOTICE']
};
const checkPlans=e=>(data.checks||[]).filter(p=>p.symbol===e.symbol && (p.events.includes(e.id)||p.upcoming.includes(e.id)));
const checkKey=e=>'nas-review-news:'+JSON.stringify([e.symbol,e.day,e.title,checkPlans(e).map(p=>p.updated_at).sort()]);
function checked(e){
  try{return localStorage.getItem(checkKey(e))==='1'}catch{return false}
}
const needsReview=e=>checkPlans(e).length>0&&!checked(e);
function renderPlanList(){
  const all=button('planAll','',()=>choosePlan(''));
  all.append(icon('ClipboardList'),el('b','','全部计划标的'),el('span','',desk.items.length+' 条'));
  setSelected(all,!desk.symbol);
  $('#planSummary').replaceChildren(all);
  const mobileSelect=$('#phonePlan');
  mobileSelect.replaceChildren(new Option('全部计划标的 · '+desk.plans.size,''));
  const nodes=[];
  const term=$('#planSearch').value.trim().toLowerCase();
  for(const [code,plans] of desk.plans) {
    const name=data.names[code]||code;
    const items=desk.items.filter(e=>e.symbol===code);
    const amount=items.length;
    const danger=items.filter(e=>e.topic==='风险').length;
    const priority=items.filter(e=>e.important).length;
    mobileSelect.add(new Option(name+' · '+amount+' 条',code));
    if(term && !(code+name).toLowerCase().includes(term))continue;
    const b=button('planStock','',()=>choosePlan(code));
    setSelected(b,desk.symbol===code);
    const top=el('div','planLine');
    top.append(el('b','',name),el('span','muted',code),el('span','planN',amount+' 条'));
    const bottom=el('div','planLine');
    const label=plans.length>1?plans.length+' 条计划':planLabel(plans[0]);
    bottom.append(el('span','',label));
    if(plans.every(p=>p.status==='draft'))bottom.append(tag('草稿'));
    if(danger)bottom.append(tag('风险 '+danger,'gold'));
    else if(priority)bottom.append(tag('重要 '+priority,'blue'));
    b.append(top,bottom);
    b.title=plans.map(p=>planLabel(p)+' · '+(p.status==='active'?'执行中':'草稿')).join(' / ');
    nodes.push(b);
  }
  mobileSelect.value=desk.symbol;
  $('#planList').replaceChildren(...(nodes.length?nodes:[notice(term?'未找到计划标的':'暂无计划')]));
}
function choosePlan(code){
  desk.symbol=code;
  desk.filter='all';
  desk.selected=null;
  renderDesk(true);
}
function renderDeskDetail(e){
  const target=$('#deskReader');
  if(!e){target.replaceChildren(notice('暂无匹配消息'));return}
  const item=story(e,true);
  const context=el('section','relatedPlans');
  const plans=desk.plans.get(e.symbol);
  const title=el('div','relatedHeading');
  title.append(icon('ClipboardList'),el('b','','关联计划'),el('span','',plans.length+' 条'));
  context.append(title);
  for(const p of plans) {
    const line=el('div','planLine');
    const updated=chinaDate(p.updated_at);
    line.append(el('b','',planLabel(p)),tag(p.status==='active'?'执行中':'草稿',p.status==='active'?'blue':''),
      el('span','muted',day(updated)+' 更新'));
    context.append(line);
  }
  const after=plans.every(p=>chinaDate(p.updated_at)<e.day);
  const upcoming=e.day>data.as_of.slice(0,10);
  const triggered=checkPlans(e);
  if(triggered.length){
    const row=el('div','reviewAlert');
    const status=checked(e);
    const title=status?'本浏览器已复核':e.topic==='风险'?'风险消息 · 待人工复核':'重要事件 · 待人工复核';
    row.append(tag(title,status?'blue':'gold'));
    const ack=button('ack',status?'撤销标记':'标记已复核',()=>{
      try {
        if(status)localStorage.removeItem(checkKey(e));
        else localStorage.setItem(checkKey(e),'1');
        renderDesk();
        if(!desk.selected)$('#deskLayout').classList.remove('reading');
      }catch{ack.textContent='当前浏览器无法保存'}
    });
    row.append(ack);
    if(!offline && triggered.length>(e.insights?.length||0)) {
      const analyze=button('aiRun','复核本条',()=>requestAnalysis('event',e));
      analyze.prepend(icon('Sparkles'));row.append(analyze);
    }
    context.append(row);
    const why=upcoming?'财报预计在 3 天内披露。':after?'这条消息发布于计划更新之后。':'消息晚于其中 '+triggered.length+' 条执行中计划。';
    context.append(el('div','afterPlan',why+(e.insights?.length?'':'按规则提醒，由你判断是否调整计划。')));
  }else if(plans.some(p=>chinaDate(p.updated_at)===e.day)){
    context.append(el('div','afterPlan','与计划更新同日，先后顺序待确认。'));
  }else if(after)context.append(el('div','afterPlan','这条消息发布于计划更新之后。'));
  item.querySelector('.symbolRow').after(context);
  target.replaceChildren(item);
  target.scrollTop=0;
}
function renderDesk(reset=false){
  const now=data.as_of.slice(0,10);
  const days=Number($('#deskRange').value);
  const since=new Date(Date.parse(now)-(days-1)*86400000).toISOString().slice(0,10);
  const plans=data.desk.plans.filter(p=>p.status==='active'||(desk.drafts && p.status==='draft'))
    .sort((a,b)=>Number(b.status==='active')-Number(a.status==='active')||b.updated_at.localeCompare(a.updated_at));
  desk.plans=new Map();
  for(const p of plans){
    if(!desk.plans.has(p.symbol))desk.plans.set(p.symbol,[]);
    desk.plans.get(p.symbol).push(p);
  }
  if(!desk.plans.has(desk.symbol))desk.symbol='';
  desk.items=data.events.filter(e=>desk.plans.has(e.symbol)&&e.day>=since&&(e.day<=now||checkPlans(e).length));
  const pool=desk.items.filter(e=>!desk.symbol||e.symbol===desk.symbol);
  const rows=pool.filter(deskFilters[desk.filter][1]);
  const covered=new Set(pool.map(e=>e.symbol)).size;
  $('#deskAsOf').textContent='OpenD 快照 · '+data.as_of.slice(5,16).replace('T',' ');
  $('#planTotal').textContent=(desk.drafts?'含草稿 ':'执行中 ')+plans.length+' 条';
  $('#deskTitle').textContent=desk.symbol?(data.names[desk.symbol]||desk.symbol):'全部计划标的';
  $('#deskCoverage').textContent=desk.symbol?desk.symbol+' · 关联 '+desk.plans.get(desk.symbol).length+' 条计划':
    covered+' / '+desk.plans.size+' 个标的有消息';
  $('#clearPlan').hidden=!desk.symbol;
  renderPlanList();
  for(const b of $$('[data-plan-filter]')){
    const key=b.dataset.planFilter;
    const [label,fn]=deskFilters[key];
    b.replaceChildren(el('span','',label),el('span','count',pool.filter(fn).length));
    setSelected(b,key===desk.filter);
  }
  const list=$('#deskArticles');
  if(reset) {
    $('#deskLayout').classList.remove('reading');
    list.scrollTop=0;
  }
  if(!rows.includes(desk.selected))desk.selected=rows[0]||null;
  const nodes=[];
  if(!rows.length){
    const empty=notice('所选范围内没有匹配消息');
    if(desk.filter!=='all'||days!==30)empty.append(button('expandWindow','查看近 30 天全部消息',()=>{
      $('#deskRange').value='30';desk.filter='all';renderDesk(true);
    }));
    nodes.push(empty);
  }
  const dates=new Map();
  for(const e of rows){
    if(!dates.has(e.day))dates.set(e.day,[]);
    dates.get(e.day).push(e);
  }
  for (const [date,items] of dates) {
    const header=el('div','feedDay');
    header.append(el('b','',date.replaceAll('-',' / ')),el('span','',items.length+' 条'));
    nodes.push(header);
    for(const e of items){
      const row=button('article planArticle','',()=>{
        desk.selected=e;
        for(const b of $$('.planArticle'))b.classList.toggle('active',b===row);
        renderDeskDetail(e);
        $('#deskLayout').classList.add('reading');
      });
      row.classList.toggle('active',e===desk.selected);
      const meta=el('div','article-top');
      meta.append(el('b','',e.name),el('span','',kindLabel[e.kind]||e.kind),el('span','',e.links[0]?.source||'OpenD'));
      if(e.links.length>1)meta.append(el('span','',e.links.length+' 条原文'));
      if(e.topic==='风险')meta.append(tag('风险','gold'));
      else if(e.important)meta.append(tag('重要','blue'));
      if(e.insights?.length)meta.append(tag('AI · '+e.insights[0].result.status,'analysisTag'));
      else if(needsReview(e))meta.append(tag('待复核','gold'));
      else if(newsTone(e))meta.append(tag(newsTone(e),toneStyle[newsTone(e)]));
      row.append(meta,el('div','title',e.title));
      nodes.push(row);
    }
  }
  const scroll=reset?0:list.scrollTop;
  list.replaceChildren(...nodes);
  list.scrollTop=scroll;
  renderDeskDetail(desk.selected);
}
function wireDesk(){
  $('#draftPlans').onchange=$('#phoneDraft').onchange=e=>{
    desk.drafts=e.target.checked;
    $('#draftPlans').checked=$('#phoneDraft').checked=desk.drafts;
    renderDesk(true);
  };
  $('#planSearch').oninput=renderPlanList;
  $('#phonePlan').onchange=e=>choosePlan(e.target.value);
  $('#clearPlan').onclick=()=>choosePlan('');
  $('#deskRange').onchange=()=>{desk.selected=null;renderDesk(true)};
  for(const b of $$('[data-plan-filter]'))b.onclick=()=>{
    desk.filter=b.dataset.planFilter;
    desk.selected=null;
    renderDesk(true);
  };
}

function showHealth(h){
  const panel=$('#healthContent');
  panel.replaceChildren();
  if(!h){panel.append(notice('离线文件只展示导出时的快照。请在NAS 服务中查看采集状态。'));return;}
  const top=el('div','healthTop');
  const stateName={cache:'仅读缓存',trial:'联调中',completed:'联调结束 · 仅读缓存',collect:'自动采集中'}[h.mode];
  const stateLabel=h.backoff_seconds>0?'暂停 '+h.backoff_seconds+' 秒':h.slow?'采集已减速':stateName;
  top.append(tag(stateLabel,h.slow||h.backoff_seconds?'gold':'blue'),el('span','',h.session),
    el('span','muted','最后采集 '+(h.latest?h.latest.slice(5,19).replace('T',' '):'暂无记录')));
  panel.append(top);
  const active=['collect','trial'].includes(h.mode);
  const control=button('collectorControl',active?'暂停采集':'开启自动采集',async()=>{
    control.disabled=true;
    try{
      const res=await fetch('/api/news/collection',{method:'POST',headers:{'X-Market-Collector':active?'pause':'start'}});
      if(!res.ok)throw Error('local');
      showHealth(await res.json());
    }catch{control.textContent='切换失败，请重试';control.disabled=false}
  });
  control.title='仅在NAS 服务运行期间生效，暂停后已发出的请求会正常结束';
  top.append(control);
  const grid=el('div','healthGrid');
  for(const [label,value] of [['后台查询',h.collector],['行情直查',h.quotes],['缓存读取',h.cache_reads],['上游限频',h.upstream_limits]]){
    const item=el('div');
    item.append(el('span','muted',label),el('b','',value));
    grid.append(item);
  }
  panel.append(grid);
  const summary=el('div','healthRow');
  summary.append(el('strong','','后台采集 · 最近 30 秒'),el('b','',h.window.auto+' / 7 次'));
  panel.append(summary);
  const gauge=el('div','windowBar');
  for(let n=0;n<10;n++)gauge.append(el('i',n<h.window.auto?'used':n>=7?'reserved':''));
  panel.append(gauge,el('div','healthNote','本次运行峰值 '+h.window.peak_auto+' 次 / 30 秒，预留 3 次给手动查询。'));
  const table=el('div','healthTable');
  const tr=(...labels)=>{const row=el('div','');for(const v of labels)row.append(el('span','',v));table.append(row)};
  tr('监测范围','标的数','盘中间隔','当前配置');
  for(const x of h.tiers)tr(['','执行中计划','仅草稿','其余自选'][x.tier],x.symbols,[0,5,30,60][x.tier]+' 分钟',x.minutes+' 分钟');
  panel.append(table);
  const info=el('div','healthNote','按代码去重。财报日历每天更新，确认的同周期监控信号可提前触发查询。');
  panel.append(info);
  const recent=el('div','healthRow');
  recent.append(el('strong','','最近请求'),el('span','muted','平均耗时 '+(h.mean_ms==null?'—':h.mean_ms+' ms')+' · 失败 '+h.failures+' 次'));
  panel.append(recent);
  const log=el('div','requestLog');
  const kind={META:'计划同步',NEWS:'新闻',NOTICE:'公告',RATING:'评级',ALL:'混合',CALENDAR:'财报',QUOTE:'行情'};
  for(const e of h.recent){
    const item=el('div','');
    item.append(el('span','muted',e.at.slice(11,19)),el('span','',data.names[e.symbol]||e.symbol||'Market'),
      el('span','',kind[e.type]||e.type),el('span','muted',e.latency_ms+' ms'),el('span',e.ok?'ok':'gold',e.ok?'成功':'失败'));
    log.append(item);
  }
  if(!h.recent.length)log.append(notice('本次启动尚未请求 OpenD。'));
  panel.append(log);
  panel.append(el('div','healthNote',active?'NAS 服务正在采集，关闭页面后仍会继续。暂停后不再发出新的后台请求。':'当前没有后台轮询。页面与列表接口使用NAS 缓存，直查接口按需访问 OpenD。'));
}
function applyFresh(fresh) {
  const restore=e=>e?fresh.events.find(v=>v.symbol===e.symbol&&v.day===e.day&&v.kind===e.kind&&v.title===e.title)||null:null;
  const prev=group()?.name;
  const article=restore(state.article),selected=restore(state.event),deskArticle=restore(desk.selected);
  data=fresh;
  bySymbol.clear();
  for(const e of data.events){
    if(!bySymbol.has(e.symbol))bySymbol.set(e.symbol,[]);
    bySymbol.get(e.symbol).push(e);
  }
  state.group=Math.max(0,data.groups.findIndex(g=>g.name===prev));
  members=new Set(data.groups.flatMap(g=>g.symbols));
  for(const select of [$('#group'),$('#mobileGroup')]){
    select.replaceChildren(...data.groups.map((g,i)=>new Option(groupLabel(g)+' · '+g.symbols.length,''+i)));
    select.value=''+state.group;
  }
  state.article=article;
  state.event=selected||(state.lookup?symbolEvents(state.symbol).find(v=>v.anchor===state.lookup):firstEvent(state.symbol));
  desk.selected=deskArticle;
  $('#sampleDate').textContent=(data.quote_time||data.as_of).slice(5,16).replace('T',' ');
  const scroll=['#deskReader','#reader','#eventReader','#stocks','#deskArticles','#planList','#articles','#timeline'].map(s=>[$(s),$(s).scrollTop]);
  renderDesk();
  if(state.page!=='desk'){
    renderStocks();
    if(state.page==='news')renderFeed(false);
    else renderChart();
  }
  for(const [target,y] of scroll)target.scrollTop=y;
}
function wireHealth(){
  const dialog=$('#healthPanel');
  let fetching=false;
  async function poll(){
    if(fetching||document.hidden)return;
    if(offline){showHealth(null);return}
    fetching=true;
    try{
      const result=await fetch('/api/news/health',{cache:'no-store'});
      if(!result.ok)throw Error(result.status);
      const h=await result.json();
      if(h.revision!==data.revision){
        const response=await fetch('/api/news/snapshot',{cache:'no-store'});
        if(response.ok)applyFresh(await response.json());
      }
      if(dialog.open)showHealth(h);
    }catch{
      if(dialog.open)$('#healthContent').replaceChildren(notice('暂时无法读取采集状态，已保留当前页面数据。'));
    }finally{fetching=false}
  }
  $('#healthOpen').onclick=()=>{dialog.showModal();poll()};
  $('#healthClose').onclick=()=>dialog.close();
  if(!offline){
    setInterval(poll,15000);
    document.addEventListener('visibilitychange',poll);
  }
}

const aiLine=s=>s.replaceAll('；','。').replaceAll('：','，').replaceAll('。本次未提供对应收盘行情。','。');
function analysisCard(e,ai,full){
  const result=ai.result;
  const plan=!!ai.plan;
  const card=el('section','ai liveAnalysis');
  const label=el('div','ai-label');
  label.append(icon('Sparkles'),el('b','',plan?'AI 计划复核':e.financials?'AI 财报解读':'AI 新闻解读'));
  if(plan)label.append(tag(result.status,result.status==='重大风险'?'gold':'analysisTag'));
  card.append(label);
  if(plan && (full || e.insights.length>1)){
    card.append(el('div','aiRef',planLabel(ai.plan)+' · '+day(chinaDate(ai.plan.updated_at))+' 更新的计划'));
  }
  const point=(label,text)=>{
    const node=el('p');
    node.append(el('b','',label+'　'),document.createTextNode(aiLine(text)));
    card.append(node);
  };
  point('消息影响',result.impact);
  if(plan)point('对照计划',result.comparison);
  if(full||!plan)point('还需核实',result.verify);
  const evidence=el('div','evidenceRow');
  const item=e.financials?null:e.links[result.source-1];
  if(item){
    const source=link('依据 '+result.source+' · '+item.source,item.url);
    source.title=item.title;
    source.append(icon('ExternalLink'));evidence.append(source);
  }else evidence.append(el('span','','OpenD 财报日历'));
  const at=ai.at.slice(5,16).replace('T',' ');
  evidence.append(el('span','',ai.provider+' · '+at));
  card.append(evidence);
  if(plan||item)card.append(el('div','aiBoundary',(item?'仅依据报道标题':'依据财报指标')+(plan?'，尚未核验对应周期的交易条件。':'，未读取全文。')));
  return card;
}
function singleReview(e){
  const row=el('div','singleReview');
  const title=e.financials?'AI 解读财报':'AI 解读本条';
  const info=el('span','muted',e.financials?'仅使用财报指标':'仅使用本条的报道标题');
  const run=button('aiRun',title,async()=>{
    run.disabled=true;
    run.textContent='正在解读…';
    info.textContent='OpenClaw · invest';
    try{
      const res=await fetch('/api/news/analysis?id='+e.id+'&revision='+(data.revision||0),{method:'POST',headers:{'X-Market-Analysis':'news'}});
      const next=await res.json();
      if(!res.ok){info.textContent=reviewError[next.error]||'未能开始解读';return}
      aiState=next;
      for(let i=0;i<90 && row.isConnected;i++){
        await new Promise(done=>setTimeout(done,1600));
        if(document.hidden)continue;
        await refreshReviews();
        if(aiState?.error){info.textContent=reviewError[aiState.error]||'解读未完成';return}
        if(!aiState?.queued&&!aiState?.running)break;
      }
      if(row.isConnected)info.textContent='请等待页面同步结果';
    }catch{info.textContent=reviewError.disconnected}
    finally{run.disabled=false;run.textContent=title}
  });
  run.prepend(icon('Sparkles'));
  row.append(run,info);
  return row;
}
const reviewError={
  disconnected:'无法连接分析通道，已有结果已保留。',
  sdk_failure:'Market 分析通道暂时不可用，已保留规则提示。',
  stale_plan:'计划或新闻已更新，请同步后重新复核。',
  invalid_model_output:'返回的分析未通过格式与来源校验，已保留规则提示。',
  no_logic:'原计划缺少触发条件，无法复核。',
  channel_changed:'当前 Market 分析通道与当前配置不同，已暂停调用。',
  budget:'已到达 10 分钟内 8 次调用的保护上限，已暂停自动复核。',
  busy:'上一组分析仍在进行。',
  stale_snapshot:'数据已更新，请重新选择事件。',
  not_eligible:'仅对执行中计划的重要新消息开放。',
  cache_io:'NAS 缓存写入失败。'
};
let aiState=null,reviewPolling=false;
function aiCandidates(){
  const min=new Date(Date.parse(data.as_of.slice(0,10))-6*86400000).toISOString().slice(0,10);
  return data.events.filter(e=>e.day>=min&&checkPlans(e).length>0&&(e.links.length||e.financials));
}
function reviewPanel(){
  const s=aiState||{};
  const recent=aiCandidates();
  const completed=recent.filter(e=>e.insights?.length===checkPlans(e).length).length;
  const busy=s.batch||s.queued||s.running;
  $('#reviewTitle').textContent=busy?'复核中…':s.auto?'AI 自动复核':'AI 复核';
  if(!$('#aiPanel').open)return;
  const content=$('#aiContent');
  const head=el('div','summaryAI');
  head.append(el('b','','近 7 天 · 执行中计划'),el('span','muted','OpenClaw · invest'));
  const meter=el('div','meterAI');
  meter.append(el('strong','',completed+' / '+recent.length),el('span','','条重要消息已分析'));
  const info=el('p','muted',offline?'离线查看已保存的复核结果。':
    '对照原计划的触发说明与新闻标题或财报指标。相同计划和证据复用已保存结果。分析不会触发交易。');
  content.replaceChildren(head,meter,info);
  if(!offline){
    const actions=el('div','reviewOptions');
    const run=button('aiRun',busy?'分析中…':'复核近 7 天',()=>requestAnalysis('batch'));
    run.disabled=!!busy||completed===recent.length||!aiState;
    const control=button('aiRun',s.auto||busy?'停止后续复核':'开启自动复核',()=>requestAnalysis(s.auto||busy?'pause':'start'));
    control.disabled=!aiState;
    actions.append(run,control);content.append(actions);
    const label=s.error?(reviewError[s.error]||'分析暂时不可用。'):s.running?'正在分析 '+(data.names[s.running]||s.running)+'，可关闭此窗口。':
      s.auto?'自动复核已开启，仅处理已同步到NAS 的新证据。':'自动复核已关闭。可单独开启，采集开关保持不变。';
    content.append(el('div',s.error?'gold aiMessage':'aiMessage',label));
  }
  const list=el('div','aiResults');
  for(const e of recent){
    const b=button('reviewItem','',()=>{
      $('#aiPanel').close();
      desk.filter='all';desk.symbol=e.symbol;desk.selected=e;$('#deskRange').value='7';
      renderDesk();$('#deskLayout').classList.add('reading');
      $('#deskArticles .active')?.scrollIntoView({block:'nearest'});
    });
    const title=el('div','');
    title.append(el('b','',e.name),el('span','muted',day(e.day)),tag(e.insights?.[0]?.result.status||'待分析',e.insights?'analysisTag':''));
    b.append(title,el('span','',e.title));list.append(b);
  }
  content.append(list);
}
async function refreshReviews(){
  if(offline||reviewPolling||document.hidden)return;
  reviewPolling=true;
  try{
    const response=await fetch('/api/news/analysis/status',{cache:'no-store'});
    if(!response.ok)throw Error('status');
    aiState=await response.json();
    if((aiState.revision||0)>(data.revision||0)){
      const snapshot=await (await fetch('/api/news/snapshot',{cache:'no-store'})).json();
      if((snapshot.revision||0)>(data.revision||0))applyFresh(snapshot);
    }
    reviewPanel();
  }catch{aiState={error:'disconnected'};reviewPanel()}
  finally{reviewPolling=false}
}
async function requestAnalysis(command,e){
  if(offline)return;
  if(!$('#aiPanel').open)$('#aiPanel').showModal();
  const query=e?'?id='+e.id+'&revision='+(data.revision||0):'';
  try{
    const r=await fetch('/api/news/analysis'+query,{method:'POST',headers:{'X-Market-Analysis':command}});
    const next=await r.json();
    aiState=r.ok?next:{...aiState,error:next.error};
    reviewPanel();
  }catch{aiState={error:'disconnected'};reviewPanel()}
}
function wireReviews(){
  $('#reviewOpen').onclick=()=>{$('#aiPanel').showModal();reviewPanel();refreshReviews()};
  $('#reviewClose').onclick=()=>$('#aiPanel').close();
  if(!offline){
    refreshReviews();
    setInterval(()=>{if(aiState?.running||aiState?.batch||aiState?.queued||aiState?.auto||$('#aiPanel').open)refreshReviews()},3200);
  }
}
