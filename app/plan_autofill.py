"""Generate a form patch on explicit request. This endpoint never writes a plan."""
import re
import logging
import uuid
from datetime import datetime, timedelta, timezone
from typing import Literal

from fastapi import HTTPException, Query
from pydantic import Field

from nasmarket_scan_native import (plan_fill_blanks, plan_fill_fields, plan_fill_settlement,
                                   plan_fill_coverage, plan_fill_facts, plan_fill_claim, plan_fill_finish, plan_fill_history, plan_fill_stale)

from .agent_client import complete
from .analysis_drawings import fibonacci_for_frame
from .agent_settings import active_config, server_config
from .market_analysis import Chart, COLUMNS, SYMBOL, reference_periods, sample
from .ledger import Input, Market, Note, PlanDetails, PlanPeriod, Positive, validate_symbol


class FormDraft(Input):
    request_id: str = Field(default_factory=lambda:uuid.uuid4().hex, pattern='^[a-f0-9]{32}$')
    symbol: str = Field(max_length=32)
    period: PlanPeriod
    side: Literal['BUY', 'SELL']
    details: PlanDetails
    size: str = Field(default='', max_length=2000)
    stop: Positive | None = None
    last_close: Positive | None = None


class Suggestions(Input):
    title: str = Field(default='', max_length=100)
    entry_note: Note = ''
    exit_note: Note = ''
    risk_note: Note = ''


def agent_text(url, token, agent_id, facts, blanks):
    prompt = ('你在填写 NAS Market 的单份交易计划草稿。只根据给定数据，以中文简明描述待观察的条件。'
              '只回答 JSON 对象，仅填写 blanks 中的文本字段。title 是短标题，entry_note 是入场条件，'
              'exit_note 是退出或放弃条件，risk_note 是风险说明。打板只写首封、回封与炸板等文字条件。'
              'news 表示新闻驱动，只填写待核实的消息和确认条件。other 表示自定义入场，具体触发条件留给用户填写。'
              'period 是唯一主周期；不同周期的指标条件仅作明确标注的独立触发条件。'
              '按行情列顺序读取各周期样本；最后一根可能未收盘。区分主周期判断和高周期确认，注明缺失或过期数据。'
              '遵守 settlement 约束，区分当日新增仓位和已有可卖仓位。'
              '数据不足则写待确认的观察条件。不要编造行情、封单、账户资金或成交。不要调用工具或执行外部动作。')
    content = complete(url, token, agent_id, prompt, {'facts':facts,'blanks':blanks})
    try:
        if content.startswith('```'):
            content = re.sub(r'^\x60{3}(?:json)?\s*|\s*\x60{3}$','',content,flags=re.I)
        result = Suggestions.model_validate_json(content).model_dump()
        if not any(result[k] for k in blanks):
            raise ValueError()
        return {k:result[k] for k in blanks if result[k]}
    except (ValueError,IndexError,KeyError,TypeError,AttributeError):
        raise HTTPException(502,'OpenClaw 返回的填表内容无效，草稿已保留')


def autofill(market:Market,body:FormDraft,config):
    validate_symbol(body.symbol,market)
    d = body.details
    board = d.strategy=='limit_up'
    if board and market!='CN':
        raise HTTPException(422,'打板条件仅适用于 A 股')
    blanks = plan_fill_blanks(body)
    provider,url,token,agent = config
    if bool(url)!=bool(token):
        raise HTTPException(503,'OpenClaw 配置不完整，请同时设置网关地址和凭证')
    source = 'local'
    coverage = []
    last_close = body.last_close
    frames = []
    if blanks and provider == 'openclaw':
        if not SYMBOL.fullmatch(body.symbol):
            raise HTTPException(422, '当前行情源不支持这个标的的 K 线')
        chart = Chart(symbol=body.symbol, period=body.period, mode=d.mode)
        _, higher = reference_periods(chart)
        frames = [sample(chart, chart.period, 80)]
        if not frames[0]['bars']:
            raise HTTPException(503, '计划主周期暂无有效 K 线，请刷新行情后重试')
        frames.extend(sample(chart, period, 40) for period in higher)
        coverage,last_close = plan_fill_coverage(frames, COLUMNS.index('close'))
    patch,entry,stop,target,settlement = plan_fill_fields(market, body, last_close, blanks, not frames)
    if frames:
        facts = plan_fill_facts(market, body, frames, COLUMNS, fibonacci_for_frame(frames[0]), settlement,
                                (entry, stop, target, last_close))
        patch.update(agent_text(url,token,agent or 'default',facts,blanks))
        source = 'openclaw'
    plan_fill_settlement(patch, settlement)
    return {'source':source,'fields':patch,'coverage':coverage}


def install(route, connect_db, read_path=None):
    from .ledger import schema, now, stamp
    from .native_cache import database_error

    def storage(db):
        schema(db)
        path = read_path(db) if read_path else None
        return (path, db.execute('PRAGMA busy_timeout').fetchone()[0]) if path is not None else (None, 0)

    def claim(market, body):
        with connect_db() as db:
            path, timeout = storage(db)
            if path is not None:
                status, config = plan_fill_claim(path, timeout, market, body.symbol, body.request_id,
                                                 server_config, now, database_error)
                if status == 200:
                    return config
                if status == 409:
                    raise HTTPException(409,'填表请求编号已存在，请查看填表记录')
            db.execute('BEGIN IMMEDIATE')
            config = active_config(db)
            created = db.execute("""INSERT OR IGNORE INTO plan_fill_runs
                (id,market,symbol,provider,started,status,error) VALUES(?,?,?,?,?,'running','')""",
                (body.request_id,market,body.symbol,config[0],now())).rowcount
            if not created:
                raise HTTPException(409,'填表请求编号已存在，请查看填表记录')
            return config

    @route('autofill', 'POST', '一键填写当前交易计划草稿')
    def fill(market:Market, body:FormDraft):
        ident = body.request_id
        config = claim(market, body)
        message = ''
        status = 'failed'
        provider = config[0]
        try:
            result = autofill(market,body,config)
            provider = result['source']
            status = 'success'
            return {**result, 'request_id':ident}
        except HTTPException as exc:
            message = str(exc.detail)
            raise HTTPException(exc.status_code, message+' · 请求编号 '+ident) from exc
        except Exception as exc:
            logging.getLogger(__name__).exception('Autofill request %s failed', ident)
            message = '填表服务处理失败'
            raise HTTPException(500,message+' · 请求编号 '+ident) from exc
        finally:
            with connect_db() as db:
                path, timeout = storage(db)
                if path is not None and type(provider) is str:
                    plan_fill_finish(path, timeout, ident, status, provider, message, now, database_error)
                else:
                    db.execute('BEGIN IMMEDIATE')
                    db.execute('UPDATE plan_fill_runs SET status=?,provider=?,finished=?,error=? WHERE id=?',
                               (status,provider,now(),message,ident))

    @route('autofill/history','GET','按标的或请求编号查看填表记录')
    def history(market:Market, symbol:str | None=None, request_id:str | None=Query(None,pattern='^[a-f0-9]{32}$')):
        if symbol:
            validate_symbol(symbol,market)
        with connect_db() as db:
            path, timeout = storage(db)
            items = plan_fill_history(path, timeout, market, symbol, request_id, database_error) if path is not None else None
            if items is None:
                db.execute('BEGIN')
                where, args = ['market=?'], [market]
                for column, value in [('symbol', symbol), ('id', request_id)]:
                    if value:
                        where.append(column+'=?')
                        args.append(value)
                rows = db.execute('SELECT * FROM plan_fill_runs WHERE '+' AND '.join(where)+' ORDER BY started DESC LIMIT 30',args)
                items = [dict(row) for row in rows]
        plan_fill_stale(items, stamp(datetime.now(timezone.utc)-timedelta(minutes=4)))
        return {'items':items}
