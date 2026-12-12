import {workspaceView} from './workspaceModel';
import type {FillChartTarget} from './fillChartHistory';
import type {Period} from './indicatorControls';

type Market='US'|'CN';
type Mode='regular'|'extended'|'all';
export type Tile={symbol:string;period:Period;adjustment?:'none';fillHistory?:FillChartTarget};
type Grid={groups:{id:string}[];selectedGroupId:string;tiles:Tile[];mode:Mode};
type Focus={selected:number;featured:number;current:number;depth:boolean;sessionLocked:boolean;
 session:Mode;quick:boolean;dock:boolean;hasCharts:boolean};
type TradingEntry={kind:'strategy'}|{kind:'dock';product:'options'|'stocks'}|
 {kind:'redirect';path:string;query:[string,string][]};
function tilesView<T>(op:string,data:object){
 return workspaceView<T>('tiles',{op,...data});
}

export function chartFocus(market:Market,ws:Grid,active:number,secure:boolean){
 const {selectedGroupId,tiles,mode}=ws;
 return tilesView<Focus>('focus',{market,active,secure,selectedGroupId,tiles,mode,groups:ws.groups.map(g=>g.id)});
}
export function gridLayout(tiles:Tile[],layout:number,active:number){
 const next=tilesView<{layout:number;active:number;append:Tile[]}>('layout',{layout,active,count:tiles.length,symbol:tiles[0]?.symbol});
 return {layout:next.layout,active:next.active,tiles:next.append.length?tiles.concat(next.append):tiles};
}
export function patchChart(tiles:Tile[],index:number,patch:Partial<Tile>){
 if(!tiles[index])return tiles;
 const clear=Object.keys(patch).filter(k=>patch[k as keyof Tile]===undefined);
 const next=tilesView<Tile>('patch',{tile:tiles[index],patch,clear});
 return tiles.map((tile,i)=>i===index?next:tile);
}
export const symbolMarket=(symbol:string)=>tilesView<Market>('market',{symbol});
export function chartTarget(symbol:string,period?:Period,mode?:Mode,fillHistory?:FillChartTarget,review=false){
 return tilesView<{market:Market;period:Period;mode:Mode}>('open',{symbol,period,mode,fillHistory,review});
}
export const tradingEntry=(symbol:string,action:string,secure:boolean)=>tilesView<TradingEntry>('trade',{symbol,action,secure});
