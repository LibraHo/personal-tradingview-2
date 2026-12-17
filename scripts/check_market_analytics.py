"""Compare the market-emotion statistics panel at its real chart entries."""
import argparse
from pathlib import Path
from check_indicator_guide import inspect_page
from check_operator_login import serve

MOCK="""<script>
const net=fetch.bind(window),clock=setTimeout.bind(window);
window.emotions=[];window.pending=[];window.analyticsPaths=[];window.delays=[];
window.setTimeout=(fn,ms,...args)=>{if(ms===2500){delays.push(ms);ms=5}return clock(fn,ms,...args)};
window.fetch=(path,init)=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(code,body)=>new Response(JSON.stringify(body),{status:code});
 if(path.includes('/radar/limit-up'))return Promise.resolve(reply(200,{sealed:[],broken:[],dates:[],trade_date:'2026-11-26'}));
 if(path.includes('/radar/emotion?'))return new Promise(done=>emotions.push((code,body)=>done(reply(code,body))));
 if(path.includes('/radar/analytics?')){
  analyticsPaths.push(path);return new Promise(done=>pending.push((code,body)=>done(reply(code,body))));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply(200,{value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply(200,{value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply(200,{authenticated:true,csrf:'fixture'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY=r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const find=(label,scope=document)=>[...scope.querySelectorAll('button')].find(e=>e.textContent===label);
 const until=async f=>{for(let i=0;i<180;i++){if(f())return;await frame()}throw Error('analytics '+document.body.innerText.slice(0,420))};
 const cn=location.search.includes('CN'),market=cn?'CN':'US';
 await until(()=>find('市场雷达')&&find('A 股'));
 if(cn){find('A 股').click();await frame()}
 find('市场雷达').click();
 const refresh=()=>find('刷新扩展统计'),panel=()=>refresh().parentElement;
 const enter=async()=>{
   const label=cn?'打板行情':'全球指数';
   await until(()=>find(label));find(label).click();
   await until(()=>refresh()&&pending.length);
 };
 const state=()=>({text:panel().innerText,disabled:refresh().disabled,
  paragraphs:[...panel().querySelectorAll('h3,h4,p,strong,button,summary')].map(n=>[n.tagName,n.textContent,n.getAttribute('role')]),
  layout:[...panel().querySelectorAll('h3,.emotion-cards,.radar-member-list,details')].map(e=>{const r=e.getBoundingClientRect();return [r.x,r.y,r.width,r.height]}),
  details:panel().querySelector('details')?.open??null,injected:!!panel().querySelector('img')});
 const captureEmotion=()=>{const radar=document.querySelector('.market-radar');
   return {stats:[...(radar.querySelector('.emotion-cards')?.querySelectorAll('article')||[])].map(e=>e.innerText),
     bins:[...radar.querySelectorAll('.emotion-bin')].map(e=>[e.innerText,e.querySelector('i').className,e.querySelector('i').style.width]),
     notes:[...radar.querySelectorAll('.radar-meta,.radar-warning,.radar-error')].map(e=>e.textContent),
     loading:[...radar.querySelectorAll('[role="status"]')].map(e=>e.textContent),injected:!!radar.querySelector('img')};};
 const emotion=[];
 await until(()=>emotions.length);
 emotion.push(captureEmotion());
 emotions.shift()(200,{stale:true,error:'上游 <错>',scope:'<范围>',up:15,down:5,flat:2,net_advances:10,up_ratio:64.25,limit_down:0,
  bins:[{label:'<img>',side:'up',count:7},{label:'下跌',side:'down',count:3},{label:'跨零',side:'unknown',count:1},{label:'零',side:'flat',count:0}],
  updated:1762069800,source:'源 <&>',coverage_note:'覆盖',time_note:'时刻'});
 await until(()=>document.querySelector('.emotion-bin'));emotion.push(captureEmotion());
 find('刷新',document.querySelector('.review-page-header')).click();await until(()=>emotions.length);
 emotions.shift()(503,{detail:'市场情绪暂不可用'});await until(()=>document.querySelector('.radar-error'));emotion.push(captureEmotion());
 await enter();const initial=state();
 const running={status:'running',done:2,total:8,updated:1762069800};
 pending.shift()(200,running);await until(()=>pending.length&&refresh().disabled);const busy=state();
 const base={trade_date:'2026-11-27',scope:'样本 <&>',source:'测试来源',definition:'定义'};
 const users={...base,denominator:1,expected:3,coverage:1/3,above_ma20_ratio:0.0125,above_ma50_ratio:null,
  new_high:1,new_low:0,up_ratio:1,high_low_denominator:1,industry_diffusion:{up:1,denominator:2},
  rows:[{symbol:'US.AAPL',change:1.005}],failures:[{symbol:'US.SPY',error:'权限 <缺失>'}],
  proxies:[{symbol:'US.IWM',name:'罗素2000',change:-2.125},{symbol:'US.SPY',name:'标准普尔',error:'未授权'}]};
 const one={trade_date:base.trade_date,source:'测试',coverage:0.125,rows:[{symbol:'SH.600000'}]};
 const chinese={...base,previous_trade_date:'2026-11-26',coverage_note:'覆盖口径',definition:null,
  broken_count:2,broken_rate:0.25,max_streak:null,
  pools:{up:one,broken:{...one,stale:true},down:{error:'旧数据',rows:null},strong:one},
  promotion_error:'昨日数据不足',warnings:['样本不全 <img>'],levels:[{level:2,count:1,stocks:[{symbol:'SH.600000',name:'样本 <股>'}]}],
  promotion:[{from:1,to:2,success:3,denominator:7,rate:3/7}],feedback:{strong:{error:'暂缺'},previous:{average_change:2.125,
  up_ratio:0.75,denominator:3,expected:4,coverage:0.75,definition:'只纳入当日'}}};
 const complete={...running,status:'completed',result:cn?chinese:users};
 pending.shift()(200,complete);await until(()=>!refresh().disabled&&panel().querySelector('article'));const loaded=state();
 if(!cn){panel().querySelector('summary').click();await frame()}
 const expanded=state();
 refresh().click();await until(()=>pending.length);const during=state();const stale=pending.shift();
 refresh().click();await until(()=>pending.length);pending.shift()(503,{detail:'<行情错误>'});
 await until(()=>panel().querySelector('[role="alert"]'));stale(200,complete);await frame();const failed=state();
 refresh().click();await until(()=>pending.length);pending.shift()(200,{...running,error:'部分样本不可用'});await until(()=>pending.length&&refresh().disabled);
 pending.shift()(503,{});await until(()=>panel().innerText.includes('统计请求失败'));const pollError=state();
 // Reenter the panel to exercise the row action through the actual workspace callback.
 find('市场情绪').click();await frame();await enter();
 pending.shift()(200,complete);await until(()=>panel().querySelector('.radar-member-list button'));
 panel().querySelector('.radar-member-list button').click();await until(()=>!refresh());
 const opened=document.body.innerText.includes(cn?'SH.600000':'US.IWM');
 return {initial,busy,loaded,expanded,during,failed,pollError,emotion,paths:analyticsPaths,delays,opened,market};
})()"""


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--v1',type=Path)
    parser.add_argument('--dist',type=Path,default=Path(__file__).resolve().parents[1]/'app/static')
    args=parser.parse_args()
    for route,width,market in [('/',1100,'US'),('/chart',390,'CN')]:
        def capture(dist):
            with serve(dist,mock=MOCK) as origin:
                return inspect_page(origin+route+'?fixture='+market,width,'dark',REPLAY)
        data=capture(args.dist)
        assert not data['loaded']['injected'] and data['opened']
        assert len(data['emotion'][1]['stats'])==(7 if market=='CN' else 5)
        assert not data['initial']['disabled'] and data['busy']['disabled']
        assert 'Error: <行情错误>' in data['failed']['text'] and '统计请求失败' in data['pollError']['text']
        assert data['delays']==[2500,2500],data['delays']
        if args.v1:
            old=capture(args.v1/'app/static')
            for key in old:
                assert data[key]==old[key],(key,data[key],old[key])
        print(f'{route} {width}px {market} sources, statistics, polling and chart actions verified')


if __name__=='__main__':
    main()
