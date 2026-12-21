export class BarConnectionError extends Error {}

// Retry only an interrupted browser GET (including an interrupted body).
// The feed still owns cache policy, request IDs and adjustment validation.
export async function readBarSnapshot(url:string, signal:AbortSignal, current:()=>boolean){
 const read=async()=>{
  const response=await fetch(url,{signal});
  return {ok:response.ok, payload:await response.json()};
 };
 try{return await read()}
 catch(error){
  if(!(error instanceof TypeError)||signal.aborted||!current())throw error;
  await new Promise<void>(resolve=>{
   const finish=()=>{clearTimeout(timer);signal.removeEventListener('abort',finish);resolve()};
   const timer=setTimeout(finish,1200);
   signal.addEventListener('abort',finish,{once:true});
  });
  if(signal.aborted||!current())throw error;
  try{return await read()}
  catch(retryError){
   if(retryError instanceof TypeError&&!signal.aborted&&current())throw new BarConnectionError(retryError.message);
   throw retryError;
  }
 }
}
