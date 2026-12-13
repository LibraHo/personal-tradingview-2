export const sections = [
  {id:'appearance',label:'K 线与配色'},
  {id:'indicators',label:'指标管理'},
  {id:'cache',label:'数据与缓存'},
  {id:'connection',label:'OpenD 连接'},
  {id:'agents',label:'AI 助手'},
  {id:'notifications',label:'消息推送'},
  {id:'api',label:'API 管理'},
] as const;

export type SettingsTab = typeof sections[number]['id'];

export function requiresLogin(tab:SettingsTab){
  return ['connection','agents','notifications','api'].includes(tab);
}

export function destination(url:URL){
  if(url.pathname.replace(/\/$/,'')==='/trade')return '交易平台';
  const selected=sections.find(section=>section.id===url.searchParams.get('settings'));
  return selected?.label ?? (url.searchParams.get('view')==='api'?'接口目录':'安全看盘');
}
