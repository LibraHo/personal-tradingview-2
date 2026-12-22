import {editor,operand,type Rule} from './scannerEditor';

export const closeOnlyRule=(rule:Rule)=>[rule.left,rule.right].some(
  item=>item.name==='CHANLUN'&&item.line.endsWith('_LOCKED'),
);

type Signal={label:string;detail:string;rule:Rule};
export const signalGroups:Record<string,Signal[]>=Object.fromEntries(
  editor.watchGroups.map(([group,signals])=>[group,signals.map(([label,detail,left,op,right])=>({
    label,detail,rule:{left:operand(...left),op,right:operand(...right)},
  }))]),
);
