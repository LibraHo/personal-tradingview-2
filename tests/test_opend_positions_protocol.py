"""Replay account authorization followed by the public broker's position query."""
import importlib.util
import json
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import Mock, patch

from app import opend_accounts, opend_portfolio
from app.broker_provider import ArchiveError, BrokerRejected
from app.opend_broker import OpenDBroker


def replay():
    log = ModuleType('moomoo.common.ft_logger')
    log.logger, log.FTLog = Mock(), Mock()
    sys.modules[log.__name__] = log
    from datetime import date, datetime, timezone
    from moomoo import OpenSecTradeContext
    from moomoo.common import utils
    from moomoo.common.constant import ProtoId
    from moomoo.common.pb import (Trd_GetAccList_pb2 as accounts, Trd_GetPositionList_pb2 as positions,
                                  Trd_GetFunds_pb2 as funds, Trd_GetOrderList_pb2 as orders, Trd_GetMaxTrdQtys_pb2 as capacity)

    from moomoo.common.pb import Trd_GetOrderFillList_pb2 as today, Trd_GetHistoryOrderFillList_pb2 as history

    reference = OpenDBroker
    if root := os.getenv('NAS_MARKET_V1_REFERENCE'):
        spec = importlib.util.spec_from_file_location('app._positions_reference', Path(root)/'app/opend_broker.py')
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        reference = module.OpenDBroker

    ids = [2**64 - 3, 2**63 + 1]
    authorized = accounts.Response(retType=0)
    for i, acc_id in enumerate(ids):
        row = authorized.s2c.accList.add(accID=acc_id, trdEnv=i)
        row.trdMarketAuthList.extend([1, 2])
    denied = accounts.Response(retType=-3, retMsg='拒绝'*340)
    full = positions.Response(retType=0)
    for i, market in enumerate([1, 2, 31, 32, 41, 51, 61, 71, 81, 91, 101, 111, 900]):
        row = full.s2c.positionList.add(positionID=2**64 - 1 - i, positionSide=i%3-1,
                  code='BRK.B', name='测试', qty=i+0.25, canSellQty=i-1, price=-0.0,
                  val=float('inf') if i == 2 else i/3, plVal=float('nan') if i == 1 else -1,
                  secMarket=market, trdMarket=market, averagePlRatio=0.12345)
        row.jpAccType, row.strategyType, row.positionType, row.currency = i, i, i%4, i
        if i%2:
            row.costPrice = row.averageCostPrice = row.dilutedCostPrice = 1.23
            row.accID = row.comboID = 2**64-1
            row.plRatio = float('nan')
            for field in ['td_plVal','td_trdVal','td_buyVal','td_buyQty','td_sellVal','td_sellQty',
                          'unrealizedPL','realizedPL','payoutIfWin']:
                setattr(row, field, i+0.123)
    full.s2c.positionList.add()
    error = positions.Response(retType=-91, retMsg='error'*175)

    balances = funds.Response(retType=0)
    totals = balances.s2c.funds
    for field in totals.DESCRIPTOR.fields:
        if field.type == field.TYPE_DOUBLE:
            setattr(totals, field.name, 0.125 if field.number % 3 else float('inf'))
    totals.riskLevel, totals.riskStatus, totals.isPdt, totals.pdtSeq = 3, 7, False, '0,1,2'
    totals.dtStatus, totals.exposureLevel, totals.currency = 2, 5, 2
    for i in range(1,11):
        totals.cashInfoList.add(currency=i,cash=-i,availableBalance=i/2,netCashPower=i*5)
    totals.cashInfoList.add(currency=2,cash=8,availableBalance=55)
    for i in [1,2,3,4,8,6,15,111,112,900]:
        totals.marketInfoList.add(trdMarket=i,assets=i*10)
    totals.marketInfoList.add(trdMarket=2)
    other = funds.Response(retType=0)
    other.s2c.funds.isPdt = True
    other.s2c.funds.pdtSeq = ''
    other.s2c.funds.riskLevel = other.s2c.funds.dtStatus = other.s2c.funds.exposureLevel = 900

    order_book = orders.Response(retType=0)
    for i in range(33):
        order = order_book.s2c.orderList.add(code='BRK.B', name='离线', orderIDEx='000'+str(2**64+i),
                    qty=i+0.25, createTime='2026-10-01 09:35:08.001', updateTime='',
                    trdSide=i, orderType=i, orderStatus=i, secMarket=[0,2,31,111,999][i%5],
                    trdMarket=i, orderID=2**64-1-i, fillQty=i, timeInForce=i, session=i)
        if i%2:
            order.fillOutsideRTH = bool(i%3)
            order.price = order.fillAvgPrice = float('nan') if i==1 else 0.125
            order.trailValue = order.trailSpread = order.auxPrice = float('inf') if i==3 else -0.0
            order.jpAccType=order.strategyType=order.currency=order.trailType=i
            order.lastErrMsg='撤销'; order.remark=''; order.expireTime='2026-12-01'; order.orderAmount=i/3
        leg = order.comboLegs.add()
        leg.security.market = [1,2,11,21,22,31,101,999][i%8]
        leg.security.code = '股票'+str(i)
        if i%2:
            leg.side=i
            leg.qtyRatio=i/3
            leg.positionID=2**64-1
            leg.predSide=1
    order_book.s2c.orderList.add()
    power = capacity.Response(retType=0)
    limits = power.s2c.maxTrdQtys
    limits.maxCashBuy, limits.maxPositionSell = 12.5, -0.0
    limits.maxBuyBack, limits.maxCashAndMarginBuy = float('nan'), float('inf')
    limits.maxSellShort, limits.session = 0.75, 4
    limits.shortRequiredIM, limits.longRequiredIM = -0.25, 98.125

    deal_pages = []
    for kind in (today,history):
        page = kind.Response(retType=0)
        for i in range(10):
            fill = page.s2c.orderFillList.add(fillID=2**64-i-1, code='SPY', secMarket=2, name='样本',
                                               qty=0.5, price=320.25, createTime='2026-10-15 15:50:00.25')
            if i:
                fill.trdSide, fill.trdMarket, fill.jpAccType = i,i,i
                fill.orderIDEx,fill.counterBrokerID,fill.counterBrokerName = str(2**63+i),i,'经纪'
                fill.status = i-1
            if i==8:
                fill.price, fill.qty = float('nan'),float('inf')
            if i==9:
                fill.secMarket, fill.price = 31,-0.
        deal_pages.extend([page,kind.Response(retType=0),kind.Response(retType=-1,retMsg='成交读取失败')])
    valid_today,valid_history = today.Response(retType=0),history.Response(retType=0)
    for page in (valid_today,valid_history):
        for i, stamp in enumerate(('2026-10-14 23:59:59.999','2026-10-15 00:00:00','2026-10-16 00:00:00')):
            page.s2c.orderFillList.add(fillID=2**63+3+i, code='SPY',secMarket=2,
                 qty=i+1.0,price=321.25,createTime=stamp,trdMarket=2,trdSide=1,status=(i+1)%3)
    class Context(OpenSecTradeContext):
        def __init__(self, native, account_reply, position_reply):
            self._OpenTradeContextBase__security_firm = 'FUTUINC'
            self._OpenTradeContextBase__trd_category = 'SECURITY'
            self._OpenTradeContextBase__trd_mkt = 'US'
            self._OpenTradeContextBase__need_general_sec_acc = True
            self._OpenTradeContextBase__last_acc_list = []
            self.native = native
            self.replies = {ProtoId.Trd_GetAccList:account_reply, ProtoId.Trd_GetPositionList:position_reply,
                            ProtoId.Trd_GetOrderFillList:position_reply, ProtoId.Trd_GetHistoryOrderFillList:position_reply,
                            ProtoId.Trd_GetFunds:position_reply, ProtoId.Trd_GetOrderList:position_reply, ProtoId.Trd_GetMaxTrdQtys:position_reply}
            self.frames = []

        def get_sync_conn_id(self): return 12
        def get_login_user_id(self): return 24
        def close(self, *args): pass

        def _get_sync_query_processor(self, pack, unpack):
            assert (pack in (opend_accounts._pack, opend_portfolio._pack_positions, opend_portfolio._pack_fills, opend_portfolio._pack_funds, opend_portfolio._pack_orders, opend_portfolio._pack_capacity)) == self.native
            def query(**kwargs):
                status, detail, frame, proto, serial = pack(**kwargs)
                self.frames.append((proto, serial, frame))
                return (status, detail, None) if status else unpack(self.replies[proto])
            return query

    def run(native, env, acc, accs, reply, refresh=True, ticket=None):
        ctx = Context(native, accs, reply)
        if isinstance(reply, tuple):
            ctx.replies[ProtoId.Trd_GetHistoryOrderFillList],ctx.replies[ProtoId.Trd_GetOrderFillList],end = reply
        broker = (OpenDBroker if native else reference)()
        broker.ctx = ctx
        with patch.object(opend_accounts, 'supported', wraps=opend_accounts.supported) as supported:
            if not native:
                supported.side_effect = None
                supported.return_value = False
            try:
                fetch = broker.funds if isinstance(reply,funds.Response) else broker.positions
                if ticket:
                    symbol,kind,session,order_id=ticket
                    order={'acc_id':str(acc),'env':env,'code':symbol,'order_type':kind,'session':session,'reference_price':123.75}
                    data=broker.capacity(order,order_id)
                elif isinstance(reply,tuple):
                    data=broker.archive_fills(str(acc),date(2026,10,14),end,datetime(2026,10,15,20,0,tzinfo=timezone.utc))
                elif isinstance(reply,(today.Response,history.Response)):
                    interval=('2026-10-01 00:00:00','2026-10-16 00:00:00') if isinstance(reply,history.Response) else None
                    if native:
                        data=opend_portfolio.fills(ctx,acc,env,interval)
                    elif interval:
                        data=broker.unpack(ctx.history_deal_list_query(acc_id=acc,trd_env=env,deal_market='US',start=interval[0],end=interval[1]))
                    else:
                        data=broker.unpack(ctx.deal_list_query(acc_id=acc,trd_env=env,deal_market='US',refresh_cache=True))
                elif isinstance(reply,orders.Response):
                    data=broker.orders(str(acc),env,refresh)
                else:
                    data=fetch(str(acc),env)
                result=('ok',data)
            except (BrokerRejected,ArchiveError) as error:
                result = ('error', str(error))
        return json.dumps([result,ctx._OpenTradeContextBase__last_acc_list],ensure_ascii=False,allow_nan=False,default=vars), ctx.frames

    comparisons = 0
    with patch.object(utils, 'get_unique_id32', return_value=55):
        for wire in [utils.ProtoFMT.Json, utils.ProtoFMT.Protobuf]:
            for encrypted in [False, True]:
                with (patch.object(utils.SysConfig, 'get_proto_fmt', return_value=wire),
                      patch.object(utils.FutuConnMng, 'is_conn_encrypt', return_value=encrypted),
                      patch.object(utils.FutuConnMng, 'encrypt_conn_data', side_effect=lambda _, b:(0,'',b[::-1]))):
                    for env, acc, ledger in [('REAL',ids[1],authorized), ('SIMULATE',ids[0],authorized),
                              ('REAL',0,authorized), ('SIMULATE',ids[1],authorized), ('OTHER',0,authorized),
                              ('REAL',0,accounts.Response(retType=0)), ('SIMULATE',0,accounts.Response(retType=0)),
                              ('REAL',ids[1],denied), ('REAL',2**66,authorized), ('REAL',-1,authorized)]:
                        for reply in [*deal_pages,(valid_history,valid_today,date(2026,10,15)),
                                      (valid_history,valid_today,date(2026,10,14))]:
                            args=(env,acc,ledger,reply)
                            old,new=run(False,*args),run(True,*args)
                            assert new==old,(env,acc,wire,encrypted,old,new)
                            comparisons+=1
                        for reply in [full,positions.Response(retType=0),error,balances,other,
                                      funds.Response(retType=0),funds.Response(retType=-9,retMsg='离线')]:
                            args = (env,acc,ledger,reply)
                            old, new = run(False,*args), run(True,*args)
                            assert new == old, (env,acc,wire,encrypted,new,old)
                            comparisons += 1
                        for reply in [order_book, orders.Response(retType=0), orders.Response(retType=-99,retMsg='交易柜台离线'*200)]:
                            for refresh in (True,False):
                                args=(env,acc,ledger,reply,refresh)
                                old,new=run(False,*args),run(True,*args)
                                assert old==new,(env,acc,wire,encrypted,refresh,old,new)
                                comparisons+=1
                        for reply in [power, capacity.Response(retType=0), capacity.Response(retType=-1,retMsg='查询失败')]:
                            for ticket in [('US.BRK.B','NORMAL','ALL',None),('US.AAPL260101C00200000','MARKET','RTH','00012345678901234567890'),
                                           ('SH.600000','NORMAL','ETH',''),('INVALID','NORMAL','RTH',None),
                                           ('US.MSFT','NORMAL','oops',None)]:
                                args=(env,acc,ledger,reply,True,ticket)
                                old,new=run(False,*args),run(True,*args)
                                assert old==new,(env,acc,wire,encrypted,ticket,old,new)
                                comparisons+=1
    return comparisons


class PositionsProtocolTests(unittest.TestCase):
    def test_missing_and_damaged_page(self):
        self.assertEqual(opend_portfolio.opend_positions_page(b''), (-1,'',None))
        self.assertEqual(opend_portfolio.opend_positions_page(bytes([8,0])), (0,'',[]))
        with self.assertRaises(ValueError):
            opend_portfolio.opend_positions_page(bytes([8]))

    @unittest.skipUnless(importlib.util.find_spec('moomoo'), 'requires pinned SDK')
    def test_read_and_account_selection_against_sdk(self):
        env = {**os.environ, 'PYTHONPATH':os.pathsep.join(sys.path)}
        proc = subprocess.run([sys.executable,__file__,'replay'], env=env, capture_output=True, text=True)
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertIn('1440 portfolio replays',proc.stdout)


if __name__ == '__main__' and 'replay' in sys.argv:
    print(replay(), 'portfolio replays')
