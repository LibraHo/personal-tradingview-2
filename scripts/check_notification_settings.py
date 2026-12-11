"""Replay notification profile editing and delivery history against a simulated API."""
from check_agent_settings import compare_settings

MOCK = r"""<script>
const net=fetch.bind(window);window.replies=[];window.requests=[];window.prompts=[];
window.confirm=msg=>{prompts.push(msg);return window.allowConfirm};
window.fetch=(path,init={})=>{
 if(typeof path!=='string'||!path.startsWith('/api/'))return net(path,init);
 const reply=(status,value)=>new Response(JSON.stringify(value),{status,headers:{'Content-Type':'application/json'}});
 if(path.startsWith('/api/trade/notifications/')){
  requests.push([path,init.method,init.cache,init.headers,init.body?JSON.parse(init.body):null]);
  return new Promise((res,rej)=>replies.push((s,v)=>s?res(reply(s,v)):rej(new TypeError('offline'))));
 }
 if(path.endsWith('/settings/workspace'))return Promise.resolve(reply(200,{value:{}}));
 if(path.endsWith('/settings/theme'))return Promise.resolve(reply(200,{value:'dark'}));
 if(path==='/api/trade/auth')return Promise.resolve(reply(200,{authenticated:true,csrf:'synthetic'}));
 return new Promise(()=>{});
};
</script>"""

REPLAY = r"""(async()=>{
 const frame=()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
 const until=async f=>{for(let i=0;i<160;i++){if(f())return;await frame()}throw Error('notification: '+document.body.innerText.slice(-500))};
 const box=()=>document.querySelector('.notification-settings'),q=s=>box().querySelector(s),all=s=>[...box().querySelectorAll(s)];
 const snapshots=[];
 const record=async(label)=>{
  await frame();
  const region=box(),root=region.getBoundingClientRect();
  snapshots.push({label,text:region.innerText.trim(),aria:region.getAttribute('aria-label'),prompts:prompts.slice(),
   controls:all('button,input,select,textarea,details').map(e=>[e.tagName,e.type,e.value,e.checked,e.open,e.required,
     e.placeholder,e.autocomplete,e.title,e.matches(':disabled'),e.validity?.valid]),
   links:all('a').map(a=>a.href.replace(/:\d+(?=\/chart)/,':port')),
   position:all('h3,h4,input,select,textarea,summary,button,article').map(e=>{const r=e.getBoundingClientRect();
     return [r.x-root.x,r.y-root.y,r.width,r.height]})});
 };
 const fill=(e,v)=>{const proto=e.tagName==='TEXTAREA'?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;
  Object.getOwnPropertyDescriptor(proto,'value').set.call(e,v);e.dispatchEvent(new Event('input',{bubbles:true}))};
 const choose=(e,v)=>{e.value=v;e.dispatchEvent(new Event('change',{bubbles:true}))};
 const button=t=>all('button').find(b=>b.textContent===t);
 const reply=async(s,v)=>{await until(()=>replies.length);replies.shift()(s,v);await frame()};
 const save=()=>q('button[type=submit]').click();
 const channel={id:'fixture-a',name:'桌面',enabled:true,format:'json',title_field:'title',body_field:'body',
   success_field:'',success_value:'',extra_fields:{z:'先',a:'后'},daily_limit:100,has_url:true,has_headers:true};
 const second={...channel,id:'fixture-b',name:'手机',enabled:false};
 const records=['pending','sending','accepted','retry','failed','unknown','cancelled','unrecognized'].map((status,i)=>({
  status,id:'r'+i,channel_id:i===1?second.id:channel.id,event_id:['test:0','signal','started:2'][i%3],
  created:1680000000+i,attempts:i,error:i===4?'<b>故障</b>':''}));
 await until(box);await record('initial');
 if(location.protocol!=='https:')return {snapshots,requests};
 await reply(0);await record('offline');button('重新读取').click();await record('retry');
 await reply(401,{});await record('unauthorized');button('重新读取').click();
 await reply(200,{channels:[],records:[]});await record('empty');
 const name=()=>q('input[maxlength="80"]'),url=()=>q('input[type=url]'),adv=()=>q('.notify-advanced'),
  profile=()=>q('.notify-library select'),hist=()=>q('.notify-history');
 name().focus();fill(name(),' 台式机 ');await frame();if(document.activeElement!==name())throw Error('focus lost');
 fill(url(),'https://receiver.invalid/inbox');adv().open=true;await record('new draft');
 const headers=()=>all('textarea')[0],extra=()=>all('textarea')[1];
 fill(headers(),'[broken');save();await record('header syntax');
 fill(headers(),'{"api":9}');save();await record('header type');
 fill(headers(),' { "X-Fixture":"temporary" } ');fill(extra(),'null');save();await record('extra type');
 fill(extra(),' {"note":"测试"} ');choose(q('.notify-fields select'),'form');fill(q('input[type=number]'),'7');
 save();save();await record('saving');await reply(422,{detail:'fixture <input> invalid'});await record('retained');
 save();await reply(200,channel);await record('saved');
 const edit=()=>{adv().open=true;fill(url(),'https://replacement.invalid/');fill(name(),'修改')};
 edit();await record('replace address');window.allowConfirm=false;button('新建方案').click();await record('keep draft');
 window.allowConfirm=true;button('新建方案').click();await record('discard draft');
 fill(name(),'手机');fill(url(),'https://receiver.invalid/second');save();await reply(200,second);await record('saved second');
 edit();window.allowConfirm=false;choose(profile(),channel.id);await record('cancel selection');
 window.allowConfirm=true;choose(profile(),channel.id);await record('switch');
 button('发送测试消息').click();button('发送测试消息').click();await record('testing');
 await reply(200,{queued:true});await reply(503,{});await record('refresh error');
 button('刷新记录').click();await reply(200,{channels:[second,channel],records});await record('delivery status');
 choose(profile(),second.id);await record('channel filter');adv().open=true;await frame();
 window.allowConfirm=false;button('删除此方案').click();await record('retain');
 window.allowConfirm=true;button('删除此方案').click();await reply(401,{});await record('expired');
 button('删除此方案').click();await reply(200,{});await record('removed');
 save();await reply(0);await record('update offline');save();await reply(200,channel);await record('updated');
 button('新建方案').click();hist().open=true;await record('all records');
 return {snapshots,requests};
})()"""


if __name__ == '__main__':
    compare_settings(__doc__, 'notifications', MOCK, REPLAY)
