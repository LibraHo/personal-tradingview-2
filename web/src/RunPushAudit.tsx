import {useMemo} from 'react';
import {receiptsHtml} from './scanHistoryModel';

export default function RunPushAudit({job}:{job:Record<string,any>}) {
  const html=useMemo(()=>receiptsHtml(job),[job]);
  return <section className="scan-audit" aria-label="本次推送记录" dangerouslySetInnerHTML={{__html:html}}/>;
}
