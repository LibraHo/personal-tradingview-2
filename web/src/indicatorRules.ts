import {workspaceView} from './workspaceModel';

function rules<T extends object>(op:string,data:object={}):T {
 const result=workspaceView<T|{error:string}>('indicator_rules',{op,...data});
 if('error' in result)throw Error(result.error);
 return result;
}

export const tdxMetadata=rules<{labels:Record<string,string>;resonance:string[]}>('metadata');

export function movingAverages(name:string,params:Record<string,unknown>){
 const legacy=params.period!==undefined;
 const n=Number(params.period);
 const period=Number.isFinite(n)?n:String(n);
 const periods=params.periods;
 // Preserve explicit null and reject non-numeric array entries without serializing arbitrary nested objects.
 const list=periods===undefined?undefined:Array.isArray(periods)?periods.map(n=>typeof n==='number'?n:null):null;
 return rules<{lines:[string,number|string][]}>('averages',{name,legacy,period,periods:list}).lines;
}

type Entry={market?:string;symbolPattern?:string;period?:string};
type Scope={available:boolean;shares:string[]};
export function tdxScope(name:string,item:Entry|undefined,symbols:string[],periods?:string[]){
 // Catalog regexes use the browser's RegExp syntax, including negative lookahead.
 const pattern=item?.symbolPattern?new RegExp(item.symbolPattern):null;
 return rules<Scope>('scope',{
  name,market:item?.market,fixed:item?.period,graph:periods!==undefined,periods,
  symbols:symbols.map(symbol=>[symbol,!pattern||pattern.test(symbol)]),
 });
}
