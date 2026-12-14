import {browserInstance} from './browserModel';
import {getChartCsrf,secureChart} from './secureChart';

export const analysisPath = secureChart ? '/api/trade/market-analysis' : '/api/market-analysis';

async function responseData<T>(response:Response):Promise<T> {
  const data = await response.json().catch(()=>null);
  if (!response.ok || !data) {
    throw Error(typeof data?.detail==='string' ? data.detail :
      response.status===401 ? '请在当前看盘入口重新登录。' : '未收到分析服务的有效响应，请重试。');
  }
  return data as T;
}

function pause(signal:AbortSignal,ms:number) {
  return new Promise<void>((resolve,reject)=>{
    signal.throwIfAborted();
    const stop=()=>{window.clearTimeout(timer);reject(signal.reason)};
    const timer=window.setTimeout(()=>{signal.removeEventListener('abort',stop);resolve()},ms);
    signal.addEventListener('abort',stop,{once:true});
  });
}

export function archiveHeaders() {
  const name='market-analysis-archive-key';
  let key=localStorage.getItem(name);
  if (!key || !/^[a-f0-9]{64}$/.test(key)) {
    key=Array.from(crypto.getRandomValues(new Uint8Array(32)),n=>n.toString(16).padStart(2,'0')).join('');
    localStorage.setItem(name,key);
  }
  return {'X-Analysis-Archive':key};
}

export async function submitAnalysis(body:unknown,signal?:AbortSignal,archive=false) {
  const headers:Record<string,string>={'Content-Type':'application/json'};
  if(archive) Object.assign(headers,archiveHeaders());
  if(secureChart) headers['X-CSRF-Token']=getChartCsrf();
  const {id}=await responseData<{id:string}>(await fetch(analysisPath+'/jobs',{
    method:'POST',signal,headers,body:JSON.stringify(body),
  }));
  return id;
}

export async function readArchive<T>(suffix:string,signal?:AbortSignal) {
  return responseData<T>(await fetch(analysisPath+'/archive'+suffix,{headers:archiveHeaders(),cache:'no-store',signal}));
}

export async function waitAnalysis<T>(id:string,signal:AbortSignal,archived=false):Promise<T> {
  const path=analysisPath+'/jobs/'+encodeURIComponent(id);
  const wasm=browserInstance() as unknown as {report_poll_action(archived:boolean,failures:number,status:number):number};
  let failures=0;
  for (;;) {
    await pause(signal,1200);
    let response:Response;
    try {
      response=await fetch(path,{signal,cache:'no-store'});
    } catch(error) {
      if(signal.aborted || wasm.report_poll_action(archived,failures++,-1)===3) throw error;
      continue;
    }
    const action=wasm.report_poll_action(archived,failures,response.status);
    if(action===1){failures++;continue}
    if(action===2) return readArchive<T>('/'+encodeURIComponent(id),signal);
    const job=await responseData<{state:'running'|'done'|'failed';result:T;message?:string}>(response);
    failures=0;
    if(job.state==='done') return job.result;
    if(job.state!=='running') throw Error(job.message||'分析失败，请重试。');
  }
}

type SampleCheck={issues:string[];counts:Record<string,number>;higher:string|null};
export async function checkSample(body:Record<string,unknown>,signal:AbortSignal){
 const refs=(body.references??[]) as import('./tradeBookClient').PlanPeriod[];
 const check=(params:object)=>marketAnalysisRequest<SampleCheck>({...body,...params,preflight:true},signal);
 if(body.drawing_focus){
   const sample=await check({expanded:true});
   signal.throwIfAborted();
   if(sample.issues.length&&!window.confirm(sample.issues.join('\n')+'\n已按扩展样本读取，是否使用现有数据继续？'))return null;
   return {expanded:true,references:refs};
 }
 const first=await check({});
 signal.throwIfAborted();
 if(!first.issues.length)return {expanded:false,references:refs};
 const higher=first.higher as import('./tradeBookClient').PlanPeriod|null;
 const references=higher?[...refs,higher]:refs;
 const more='主周期最多 240 根'+(references.length?'，参考 '+references.join('、')+' 各最多 80 根':'')+
    (body.drawing_focus==='strokes'?'。缠论最多回看 639 根':'');
 if(!window.confirm(first.issues.join('\n')+'\n\n是否补取数据并继续？\n'+more+'。取消将停止本次查询。'))return null;
 const second=await check({expanded:true,references});
 signal.throwIfAborted();
 if(second.issues.length&&!window.confirm('补取后仍有以下限制\n'+second.issues.join('\n')+'\n是否按现有样本继续？'))return null;
 return {expanded:true,references};
}

export async function marketAnalysisRequest<T>(body:unknown,signal:AbortSignal,archive=false):Promise<T> {
  return waitAnalysis<T>(await submitAnalysis(body,signal,archive),signal);
}
