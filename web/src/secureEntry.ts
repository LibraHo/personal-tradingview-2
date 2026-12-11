function localHostname(hostname:string) {
 const host=hostname.replace(/^\[|\]$/g,'').toLowerCase();
 return host==='localhost'||host==='::1'||host.endsWith('.local')||
  /^(?:127\.|10\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.|169\.254\.)/.test(host)||
  (host.includes(':')&&/^(?:f[cd]|fe[89ab])/.test(host));
}

export function secureEntryOrigin(current:string,authenticatedEntry:boolean,lanOrigin='',publicOrigin='') {
 const page=new URL(current);
 if(authenticatedEntry&&page.protocol==='https:')return page.origin;
 const lan=lanOrigin?new URL(lanOrigin):null;
 if(page.protocol==='http:'&&(localHostname(page.hostname)||lan?.hostname===page.hostname)){
  page.protocol='https:';
  page.port=lan?lan.port:'8443';
  return page.origin;
 }
 if(publicOrigin)return new URL(publicOrigin).origin;
 if(page.protocol==='https:')return page.origin;
 page.protocol='https:';
 page.port=page.port==='8088'?'8443':'';
 return page.origin;
}
