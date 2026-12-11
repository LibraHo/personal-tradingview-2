export async function scannerApi(path:string,method='GET',body?:unknown,signal?:AbortSignal){
 const response=await fetch('/api/scanner/'+path,{method,signal,headers:{'Content-Type':'application/json'},body:body===undefined?undefined:JSON.stringify(body)});
 const value=await response.json();
 if(!response.ok)throw Error(typeof value.detail==='string'?value.detail:JSON.stringify(value.detail));
 return value;
}
