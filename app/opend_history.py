"""History-page adapter for OpenD 3103 on the existing SDK connection."""
import os
from datetime import datetime
from zoneinfo import ZoneInfo

from .opend_wire import pack_quote

_native_request = _native_page = None
if os.getenv('NAS_MARKET_RUST_QUOTES','1') != '0':
    try:
        from nasmarket_scan_native import (opend_history_request as _native_request,
                                           opend_history_page as _native_page)
    except ImportError:
        pass


def supported(ctx):
    if _native_request is None or _native_page is None or not callable(getattr(type(ctx),'_get_sync_query_processor',None)):
        return False
    from moomoo import OpenQuoteContext
    return (getattr(getattr(ctx,'request_history_kline',None),'__func__',None) is OpenQuoteContext.request_history_kline
            and callable(getattr(type(ctx),'get_security_firm',None)))


def _pack(code, start_date, end_date, ktype, autype, fields, max_num, conn_id,
          next_req_key, extended_time, session, security_firm):
    from moomoo.common.constant import AuType, KLType, KL_FIELD, ProtoId, SecurityFirm, Session
    from moomoo.common.pb.Qot_RequestHistoryKL_pb2 import Request
    from moomoo.common.utils import split_stock_str
    status, security = split_stock_str(code)
    if status != 0:
        return status, security, None, 0, 0
    valid_period, period = KLType.to_number(ktype)
    valid_adjustment, adjustment = AuType.to_number(autype)
    if not valid_period or not valid_adjustment:
        from moomoo.quote.quote_query import RequestHistoryKlineQuery
        return RequestHistoryKlineQuery.pack_req(code,start_date,end_date,ktype,autype,fields,max_num,conn_id,
                                                 next_req_key,extended_time,session,security_firm)
    valid_firm,firm = SecurityFirm.to_number(security_firm)
    _,session_id = Session.to_number(session)
    body = _native_request(*security,adjustment,period,start_date,end_date,max_num,
                           KL_FIELD.kl_fields_to_flag_val(fields),next_req_key,extended_time,session_id,
                           firm if valid_firm else None)
    return pack_quote(body,Request,ProtoId.Qot_RequestHistoryKL,conn_id)


def _unpack(response):
    return _native_page(response.SerializePartialToString())


def _parse_time(value,us):
    zone=ZoneInfo('America/New_York' if us else 'Asia/Shanghai')
    return int(datetime.strptime(value,'%Y-%m-%d %H:%M:%S').replace(tzinfo=zone).timestamp())


def read(ctx, *, code, start, end, ktype, autype, session, max_count, page_req_key):
    from moomoo.common.constant import KL_FIELD
    from moomoo.common.utils import normalize_start_end_date
    status, detail, start, end = normalize_start_end_date(start,end,365)
    if status:
        return status, detail, None
    remaining = max_count
    next_key = None
    complete = []
    query = ctx._get_sync_query_processor(_pack,_unpack)
    while True:
        status, detail, page = query(code=code,start_date=start,end_date=end,ktype=ktype,autype=autype,
            fields=KL_FIELD.ALL_REAL,max_num=min(1000,remaining),conn_id=ctx.get_sync_conn_id(),
            next_req_key=page_req_key,extended_time=False,session=session,security_firm=ctx.get_security_firm())
        if status:
            return status, detail, next_key
        complete.append(page)
        remaining -= len(page)
        next_key = page_req_key = page.next_key
        if remaining<=0 or page_req_key is None:
            break
    # Preserve SDK error ordering: transport/pagination completes before the
    # DataFrame path would validate prices and convert local timestamps.
    bars = []
    for page in complete:
        bars.extend(page.bars(code.startswith('US.'),_parse_time))
    return 0,bars,next_key
