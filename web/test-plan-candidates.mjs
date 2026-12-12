import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {planFields,planAvailability,candidateGroups}=await loadTS('planCandidates');
const us=planFields('US');
assert.deepEqual(us.strategies,['indicator','news','other']);
assert.equal(us.indicatorEntry,true);
assert.equal(us.sessions,true);
assert.equal(us.levelFields.length,5);
const cn=planFields('CN','limit_up','auto');
assert.deepEqual(cn.strategies,['indicator','limit_up','news','other']);
assert.equal(cn.sessions,false);
assert.equal(cn.board,true);
assert.equal(cn.indicatorEntry,false);
assert.deepEqual(cn.levelFields.map(([key])=>key),['gap_up','gap_down','take_profit']);
assert.deepEqual(planAvailability('old','new',['1d'],['1d'],false,true),
 {current:false,estimates:[],references:false,follow:false});
assert.deepEqual(planAvailability('live','live',['1d'],['1d','1w','1d'],false,true),
 {current:true,estimates:[0,2],references:true,follow:true});
assert.equal(planAvailability('live','live',['1d'],[],true,false).references,false);
const structure=[{label:'前低',period:'1d',price:45,bar_time:22}];
const refs=[
 {label:'均线',condition:{source:'EMA'}},
 {label:'触发',condition:{source:'SIXPULSE'}},
 {label:'均线',condition:{source:'SMA'}},
 {label:'防守'},
];
const list=(auto=false,period='1d')=>candidateGroups('1d',period,auto,structure,refs,
 {previous_high:'前高',previous_low:'前低',platform_high:'平台'},
 {previous_high:77,previous_low:0,platform_high:null});
const groups=list();
assert.deepEqual(groups.map(g=>g.name),['结构高低与平台','已记录的结构价位','均线与通道','信号触发价','波动与防守']);
assert.equal(groups[0].open,true);
assert.equal(groups[0].rows[0].row,structure[0]);
assert.equal(groups[0].rows[0].source,null);
assert.deepEqual(groups[1].rows,[{row:{label:'前高',period:'1d',price:77,bar_time:0},source:null}]);
assert.equal(groups[2].rows[1].row,refs[2]);
assert.equal(groups[2].rows[1].source,refs[0]);
assert.equal(groups[4].rows[0].source,refs[3]);
assert.equal(list(true).length,4);
assert.equal(list(false,'1w').length,4);
assert.deepEqual(candidateGroups('1d','1d',false,[],[],{}),[]);
