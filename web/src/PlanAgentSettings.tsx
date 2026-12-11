import {useEffect, useState} from 'react';

import {getChartCsrf,secureChart} from './secureChart';

type Provider = 'server' | 'local' | 'openclaw';
type Settings = {provider:Provider; url:string; agent:string; has_token:boolean};
const path = '/api/trade/plan-agent';

export default function PlanAgentSettings({secureUrl}:{secureUrl:string}) {
  const [config,setConfig] = useState<Settings|null>(null);
  const [token,setToken] = useState('');
  const [busy,setBusy] = useState(false), [notice,setNotice] = useState('');
  const [retry,setRetry] = useState(0), [needsLogin,setNeedsLogin] = useState(false);
  const secure = location.protocol==='https:' && secureChart;
  useEffect(()=>{
    if(!secure) return;
    const controller = new AbortController();
    async function load(){
      const response = await fetch(path,{signal:controller.signal,cache:'no-store'});
      if(response.status===401){setNeedsLogin(true);throw Error('登录已过期，请重新登录后继续配置。')}
      if(!response.ok) throw Error('读取填表设置失败（'+response.status+'）');
      const data = await response.json();
      if(!controller.signal.aborted){setConfig(data);setNotice('');}
    }
    void load().catch(e=>{if(!controller.signal.aborted)setNotice(e instanceof TypeError?'无法连接当前 NAS 的设置接口，请重新读取。':e.message)});
    return ()=>controller.abort();
  },[secure,retry]);
  async function save(){
    if(!config || busy) return;
    setBusy(true);setNotice('');
    try {
      const response = await fetch(path,{method:'PUT',headers:{'Content-Type':'application/json','X-CSRF-Token':getChartCsrf()},
        body:JSON.stringify(config.provider==='openclaw'?{provider:config.provider,url:config.url,agent:config.agent,token:token||null}:{provider:config.provider})});
      const data = await response.json();
      if(response.status===401){setNeedsLogin(true);throw Error('登录已过期，请重新登录后继续配置。')}
      if(!response.ok) throw Error(typeof data.detail==='string'?data.detail:'保存设置失败');
      setToken('');
      const saved = await fetch(path,{cache:'no-store'});
      if(!saved.ok) throw Error('配置已提交，重新读取失败，请刷新核对。');
      setConfig(await saved.json());
      setNotice('已保存，下次一键填表时生效。');
    } catch(e){setNotice(e instanceof TypeError?'未收到服务器确认，请重新打开设置核对保存结果。':(e as Error).message)} finally{setBusy(false)}
  }
  return <section className="plan-agent-settings"><h3>一键填表</h3>
    {!secure?<a href={secureUrl}>打开交易计划设置</a>:config?<fieldset disabled={busy}>
      <label>填表服务<select value={config.provider} onChange={e=>{setNotice('');setConfig({...config,provider:e.target.value as Provider})}}>
        <option value="server">沿用服务端配置</option><option value="local">仅本地规则</option>
        <option value="openclaw">OpenClaw</option><option disabled>DeepSeek 直连（预留）</option>
      </select></label>
      {config.provider==='openclaw'?<>
        <label>网关地址<input value={config.url} placeholder="http://网关主机:18789" onChange={e=>setConfig({...config,url:e.target.value})}/></label>
        <label>网关凭证<input type="password" value={token} autoComplete="new-password" placeholder={config.has_token?'原地址可留空沿用凭证':'输入网关凭证'} onChange={e=>setToken(e.target.value)}/></label>
        <label>Agent ID（可选）<input value={config.agent} placeholder="留空使用默认 Agent" onChange={e=>setConfig({...config,agent:e.target.value})}/></label>
        <small>只有点「一键填表」补文字时才调用 Agent。</small>
      </>:config.provider==='server'?<small>沿用容器中的 OpenClaw 配置。未配置时使用本地规则。</small>:null}
      <button type="button" onClick={()=>void save()}>{busy?'正在保存…':'保存设置'}</button>
    </fieldset>:!notice&&<p>正在读取设置…</p>}
    {notice&&<p role="status">{notice}</p>}
    {needsLogin?<a href={secureUrl}>重新登录并返回交易计划设置</a>:secure&&!config&&notice&&<button type="button" onClick={()=>{setNotice('');setRetry(n=>n+1)}}>重新读取</button>}
  </section>;
}
