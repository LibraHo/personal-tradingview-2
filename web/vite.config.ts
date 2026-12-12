import {defineConfig} from 'vite';
import {version} from './package.json';

// Distinguish deployment-specific builds without changing the release number.
const buildId=process.env.NAS_MARKET_BUILD;
if(buildId && !/^[0-9a-z-]+(?:\.[0-9a-z-]+)*$/i.test(buildId))throw Error('Invalid NAS_MARKET_BUILD');
const displayVersion=buildId ? `${version.split('+')[0]}+${buildId}` : version;

// The reference chart is available to browser comparison fixtures and the
// type checker only. Inspect Rollup's graph, including lazy production chunks.
export default defineConfig({
 // Module evaluation awaits the shared WASM kernels before synchronous calls.
 build:{target:['chrome89','edge89','firefox89','safari15']},
 plugins:[{
  name:'market-version',
  transformIndexHtml:html=>html.replaceAll('__MARKET_VERSION__',displayVersion),
 },{
  name:'market-chart-runtime',
  apply:'build',
  generateBundle(_,bundle){
   const chunks=Object.values(bundle).filter(item=>item.type==='chunk');
   if(!chunks.some(chunk=>chunk.isEntry&&chunk.facadeModuleId?.endsWith('/index.html')))return;
   for(const chunk of chunks){
    const dependency=Object.keys(chunk.modules).find(id=>id.includes('/node_modules/lightweight-charts/'));
    if(dependency)this.error('Chart runtime dependency in '+chunk.fileName+' from '+dependency);
   }
  },
 }],
});
