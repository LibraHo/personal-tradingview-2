import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const native = await loadTS('tradeTicket');
const current = fileURLToPath(new URL('./src',import.meta.url));
function source(dir,file) {
  const src=readFileSync(resolve(dir,file),'utf8');
  return ts.createSourceFile(file,src,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
}
function nodes(root, test) {
  const found=[];
  function visit(n) { if(test(n))found.push(n); ts.forEachChild(n,visit); }
  visit(root);
  return found;
}
function declarations(root,names) {
  return names.map(key=>{
    const vars=nodes(root,n=>ts.isVariableDeclaration(n)&&n.name.getText()===key);
    assert.equal(vars.length,1,key);
    return 'const '+vars[0].getText()+';';
  }).join('\n');
}
function button(root,label) {
  const elements=nodes(root,n=>ts.isJsxElement(n)&&n.children.some(c=>ts.isJsxText(c)&&c.text===label));
  assert.equal(elements.length,1,label);
  return elements[0].openingElement.attributes.properties.find(a=>a.name?.getText()==='onClick').initializer.expression.getText();
}
// Exercise the component's own event handlers with a synchronous capture in place of requestOrder.
function componentActions(dir) {
  const old=dir!==current, stock=source(dir,'TradeTerminal.tsx'), option=source(dir,'OptionsPanel.tsx');
  const setup=`
    const {code:symbol,code,side,qty,kind,limit,trigger,session,tif,trailType,trail,spread,
      editing,env,position:currentPosition,template,percent,fraction,followTicket,followClose,
      stopPrice,tolerance,stopMode,close}=fields;
    const closeKind=kind,closePrice=limit,closeSession=session,shortcut='close',o=editing;
    const setShortcut=()=>{};
    const events=[];
    const requestOrder=(...args)=>events.push(['request',...args]),onOrder=requestOrder;
    const setError=msg=>events.push(['error',msg]);
    const {checkedTicket,ticketBody,ticketCents,optionStopValid,optionCode}=native;
  `;
  const actions=`
    ${old?declarations(stock,['roundPrice']):''}
    ${declarations(option,['isOptionCode'])}
    ${old?declarations(option,['cents']):'const cents=ticketCents;'}
    ${declarations(option,['stopRequested','stopLimit','stopValid','send'])}
    ${declarations(stock,['order','usePosition','stopPosition','templateBuy','templateStop','submitShortcut'])}
    ${old?'':declarations(stock,['cancelOrder'])}
    const callbacks={
      order:()=>order(side), fraction:()=>usePosition(currentPosition,fraction),
      stop:()=>stopPosition(currentPosition,percent), templateBuy:()=>templateBuy(template),
      templateStop:()=>templateStop(currentPosition,template), closeStock:submitShortcut,
      cancel:${old?button(stock,'撤单'):'()=>cancelOrder(o)'}, option:()=>send(side,qty,close),
      holdingStop:${button(option,'给已有持仓挂止损')},
      stopState:()=>events.push([stopRequested,stopValid,stopLimit]),
    };
    callbacks[action](); return events;
  `;
  const js=ts.transpileModule(setup+actions,{compilerOptions:{target:ts.ScriptTarget.ES2022}}).outputText;
  return new Function('fields','action','native',js);
}
const v2=componentActions(current);
const reference=process.env.NAS_MARKET_V1_REFERENCE;
const v1=reference&&componentActions(resolve(reference,'web/src'));
const hash=createHash('sha256');
let count=0;
function check(action,fields) {
  const actual=v2(fields,action,native);
  if(v1)assert.deepEqual(actual,v1(fields,action,native),action);
  // Distinguish omitted fields, NaN, infinities and signed zero in the stored contract.
  function canon(v) {
    if(v===undefined)return ['undefined'];
    if(typeof v==='number'&&(!Number.isFinite(v)||Object.is(v,-0)))return ['number',Object.is(v,-0)?'-0':String(v)];
    if(Array.isArray(v))return v.map(canon);
    if(v&&typeof v==='object')return Object.fromEntries(Object.keys(v).sort().map(k=>[k,canon(v[k])]));
    return v;
  }
  hash.update(JSON.stringify(canon(actual))+'\n');count++;
}
const base={code:'US.BRK.B',side:'BUY',qty:'11',limit:'1.005',kind:'NORMAL',trigger:'',session:'ETH',
  tif:'GTC',trailType:'PERCENTAGE',trail:'2',spread:'.05',env:'REAL',editing:null,followTicket:false,followClose:false,
  stopPrice:'1.05',tolerance:'.04',stopMode:'STOP_LIMIT',close:false,percent:2.5,fraction:.5,
  template:{mode:'STOP_LIMIT',percent:2.5,tolerance:.05,qty:'10',name:'持仓 <方案>',extra:{group:1}}};
for(const code of ['US.BRK.B','US.AAPL261218C00100000'])for(const env of ['REAL','SIMULATE']){
  for(const px of [.00005,.12345,.99995,1,1.005,1.125,2.675,19.99,100000.75,'',null,undefined,NaN,Infinity,-0]){
    const position={code,qty:'16',can_sell_qty:'12.75',cost_price:px,cost_price_valid:true,nominal_price:px};
    const fields={...base,position,code,env};
    for(const fraction of [0,.25,.5,1])check('fraction',{...fields,fraction});
    for(const percent of [.01,2.5,50,99.99])check('stop',{...fields,percent});
    for(const mode of ['STOP','STOP_LIMIT'])for(const tolerance of [0,.05,-1,NaN]){
      check('templateStop',{...fields,template:{...base.template,mode,tolerance}});
    }
    check('templateStop',{...fields,position:{...position,cost_price_valid:false}});
    for(const percent of [0,100,NaN,undefined])check('templateStop',{...fields,template:{...base.template,percent}});
    for(const kind of ['NORMAL','MARKET','STOP','STOP_LIMIT','TRAILING_STOP','TRAILING_STOP_LIMIT']){
      for(const editing of [null,{order_id:'98765432109876543210'}])check('order',{...fields,editing,kind,limit:px,side:editing?'SELL':'BUY',followTicket:true});
      check('closeStock',{...fields,kind,limit:px,followClose:true});
    }
    check('templateBuy',{...fields,limit:px});
    check('cancel',{...fields,editing:{order_id:'浮点数范围之外-98765432109876543210'}});
  }
}
for(const stopPrice of ['', ' ','.01','0','-1','1.015','1.23','2.675','Infinity','0x10'])
 for(const tolerance of ['','.01','.011','-1','2.00','Infinity'])for(const stopMode of ['STOP','STOP_LIMIT'])
 for(const env of ['REAL','SIMULATE']){
  const fields={...base,qty:2,code:'US.AAPL261218C00100000',env,stopMode,stopPrice,tolerance};
  check('stopState',fields);check('holdingStop',fields);
  for(const side of ['BUY','SELL'])for(const close of [true,false])check('option',{...fields,side,close});
 }
const digest=hash.digest('hex');
console.log(count,'browser ticket actions',digest);
assert.equal(digest,'3ea688db32b8c43bcd0f68f7a8afc1bfdf605a19c8918a8b93eb10e242d0ae4a');
