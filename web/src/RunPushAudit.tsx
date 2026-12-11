import {useMemo} from 'react';
import {formatScanTime} from './ScanJobHistory';
import {signalAudit} from './scanHistoryModel';

export default function RunPushAudit({job}:{job:Record<string,any>}) {
  const audit=useMemo(()=>signalAudit(job),[job]);
  return <section className="scan-audit" aria-label="本次推送记录">
    <h4>本次推送记录</h4>
    {audit.message&&<p>{audit.message}</p>}
    {audit.signals.map(signal=><div key={signal.id}>
      <strong>{signal.header}</strong><small> · {formatScanTime(signal.detected)}</small>
      {signal.reason&&<p>{signal.reason}</p>}
      {signal.deliveries.map(d=><p key={d.id}>{d.prefix}{formatScanTime(d.updated)} {d.error}</p>)}
    </div>)}
    {!!audit.reasons.length&&<ul>{audit.reasons.map(reason=><li key={reason}>{reason}</li>)}</ul>}
  </section>;
}
