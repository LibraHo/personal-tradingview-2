"""Replay order commands using the official SDK with an in-memory transport."""
import importlib.util
import itertools
import os
from pathlib import Path
import subprocess
import sys
from types import ModuleType
import unittest
from unittest.mock import Mock, patch

from app import opend_accounts, opend_commands, opend_portfolio
from app.broker_provider import BrokerUncertain, TradeError
from app.opend_broker import OpenDBroker


def replay():
    log=ModuleType('moomoo.common.ft_logger')
    log.logger,log.FTLog=Mock(),Mock()
    sys.modules[log.__name__]=log
    from moomoo import OpenSecTradeContext
    from moomoo.common import utils
    from moomoo.common.constant import ProtoId
    from moomoo.common.pb import Trd_GetAccList_pb2 as accounts, Trd_ModifyOrder_pb2 as modify, Trd_PlaceOrder_pb2 as place, Trd_GetOrderList_pb2 as orders
    from moomoo.common.pb import Trd_UnlockTrade_pb2 as locking
    from moomoo.trade import trade_query

    reference=OpenDBroker
    if root:=os.getenv('NAS_MARKET_V1_REFERENCE'):
        spec=importlib.util.spec_from_file_location('app._command_reference',Path(root)/'app/opend_broker.py')
        module=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        reference=module.OpenDBroker

    account=2**64-17
    authorized=accounts.Response(retType=0)
    for i in (0,1):
        a=authorized.s2c.accList.add(accID=account-i,trdEnv=i)
        a.trdMarketAuthList.extend([1,2])
    confirmed=modify.Response(retType=0)
    confirmed.s2c.header.trdEnv=1
    confirmed.s2c.orderIDEx='000'+str(2**65)
    failed=modify.Response(retType=-2,retMsg='回报未确认'*200)

    placed=place.Response(retType=0)
    placed.s2c.orderIDEx='000'+str(2**65)
    found=orders.Response(retType=0)
    first=found.s2c.orderList.add(orderIDEx=placed.s2c.orderIDEx,code='BRK.B',secMarket=2,name='股票',
                           trdSide=1,orderType=2,orderStatus=5,qty=2.5,price=101.25,fillQty=0.5,fillAvgPrice=100,
                           createTime='now',updateTime='later',session=4,timeInForce=1,remark='cloud',fillOutsideRTH=False)
    first.jpAccType,first.currency=2,2
    found.s2c.orderList.add(orderIDEx='later order')
    empty=orders.Response(retType=0)
    class Context(OpenSecTradeContext):
        def __init__(self,native,replies):
            self.native,self.replies,self.frames=native,dict(replies),[]
            self._OpenTradeContextBase__security_firm='FUTUINC'
            self._OpenTradeContextBase__trd_category='SECURITY'
            self._OpenTradeContextBase__trd_mkt='US'
            self._OpenTradeContextBase__need_general_sec_acc=True
            self._OpenTradeContextBase__last_acc_list=[]
            self._OpenTradeContextBase__is_acc_sub_push=False
            self._ctx_unlock=None
            self.subscriptions=[]

        def _async_sub_acc_push(self,ids): self.subscriptions.append(list(ids))
        def get_sync_conn_id(self): return 2**60+73
        def get_login_user_id(self): return 24
        def close(self,*args): pass

        def _get_sync_query_processor(self,pack,unpack):
            assert (pack in (opend_accounts._pack,opend_commands._pack_lock,opend_commands._pack_modify,opend_commands._pack_place,opend_portfolio._pack_orders)) == self.native
            def exchange(**kwargs):
                status,msg,frame,proto,serial=pack(**kwargs)
                self.frames.append((proto,serial,frame))
                if status: return status,msg,None
                reply=self.replies[proto]
                if isinstance(reply,tuple):
                    self.replies[proto]=reply[1:]
                    reply=reply[0]
                if reply is None: return -1,'connection lost after write',None
                return unpack(reply)
            return exchange

    def run(native,order,cancel,replies,remark=None):
        ctx=Context(native,replies)
        broker=(OpenDBroker if native else reference)()
        broker.ctx=ctx
        serial=itertools.count(801).__next__
        with (patch.object(utils,'get_unique_id32',side_effect=serial),
              patch.object(trade_query,'get_unique_id32',side_effect=serial),
              patch.object(opend_accounts,'supported',wraps=opend_accounts.supported) as supported):
            if not native: supported.return_value=False
            try:
                result=('ok',broker.place(order,remark) if cancel is None else broker.modify(order,cancel))
            except BrokerUncertain as error:
                result=('uncertain',str(error))
        sends = [s for proto,s,_ in ctx.frames if proto in (ProtoId.Trd_ModifyOrder,ProtoId.Trd_PlaceOrder)]
        assert len(sends)<=1
        return result,ctx.frames,serial(),ctx._OpenTradeContextBase__last_acc_list

    count=0
    def lock_sequence(native,page,response,steps,warm):
        ctx=Context(native,{ProtoId.Trd_GetAccList:page,ProtoId.Trd_UnlockTrade:response})
        if warm:
            ctx._OpenTradeContextBase__last_acc_list=[{'trd_env':'REAL','acc_id':account,'security_firm':'FUTUINC'}]
        broker=(OpenDBroker if native else reference)()
        broker.ctx=ctx
        observations=[]
        with (patch.object(utils,'get_unique_id32',side_effect=itertools.count(61).__next__),
              patch.object(opend_accounts,'supported',wraps=opend_accounts.supported) as supported):
            if not native: supported.return_value=False
            for lock,password in steps:
                before=len(ctx.frames)
                try:
                    result=broker.unlock(password,lock)
                except TradeError as error:
                    result=str(error)
                    assert 'diagnostic' not in result
                observations.append((result,ctx._ctx_unlock,list(ctx.subscriptions)))
                sends=sum(proto==ProtoId.Trd_UnlockTrade for proto,_,_ in ctx.frames[before:])
                assert sends<=1
        return observations,ctx.frames,ctx._OpenTradeContextBase__last_acc_list

    base={'order_id':'000'+str(2**64+1),'acc_id':str(account-1),'env':'REAL','qty':0.75,'price':101.125}
    for fmt in [utils.ProtoFMT.Json,utils.ProtoFMT.Protobuf]:
        for encrypted in [False,True]:
            with (patch.object(utils.SysConfig,'get_proto_fmt',return_value=fmt),
                  patch.object(utils.FutuConnMng,'is_conn_encrypt',return_value=encrypted),
                  patch.object(utils.FutuConnMng,'encrypt_conn_data',side_effect=lambda _,b:(0,'',b[::-1]))):
                for ledger in (authorized,accounts.Response(retType=0),accounts.Response(retType=-1,retMsg='account diagnostic')):
                    for ack in (locking.Response(retType=0,retMsg='private diagnostic'),locking.Response(retType=-1,retMsg='private diagnostic'),None):
                        for warm in (False,True):
                            steps=[(False,None),(True,None),(False,'离线示例'),(False,''),(True,'ignored')]
                            a,b=(lock_sequence(native,ledger,ack,steps,warm) for native in (False,True))
                            assert a==b,(fmt,encrypted,warm,'trade-lock replay mismatch')
                            count+=len(steps)
                for account_page,reply in [(authorized,confirmed),(authorized,modify.Response(retType=0)),
                        (authorized,failed),(authorized,None),(accounts.Response(retType=-1,retMsg='账户不可用'),confirmed)]:
                    replies={ProtoId.Trd_GetAccList:account_page,ProtoId.Trd_ModifyOrder:reply}
                    for changes in [{},{'env':'SIMULATE','acc_id':str(account)},{'env':'OTHER'},{'acc_id':'0'},
                                    {'acc_id':'999'},{'order_id':''},{'order_id':123},{'trail_type':'wrong'},
                                    {'aux_price':99.25,'trail_type':'RATIO','trail_value':1.5,'trail_spread':0.02}]:
                        for cancel in (True,False):
                            order={**base,**changes}
                            a,b=(run(native,order,cancel,replies) for native in (False,True))
                            assert a==b,(fmt,encrypted,changes,cancel,a,b)
                            count+=1
                ticket={'env':'REAL','acc_id':str(account-1),'code':'US.BRK.B','qty':0.75,'price':100.125,
                        'side':'BUY','order_type':'NORMAL','time_in_force':'DAY','session':'ETH'}
                replies_to_test=[(authorized,placed,found),(authorized,placed,(empty,None,found)),(authorized,placed,empty),
                                (authorized,place.Response(retType=0),empty),(authorized,place.Response(retType=-1,retMsg='拒绝'*500),found),
                                (authorized,None,found),(accounts.Response(retType=-7,retMsg='无权限'),placed,found)]
                cases=[({},'cloud'),({'time_in_force':'GTC','session':'OVERNIGHT','side':'SELL'},None),
                       ({'order_type':'TRAILING_STOP_LIMIT','aux_price':20.5,'trail_type':'RATIO','trail_value':0.02,'trail_spread':0.25},'中'*21),
                       ({'code':'US.AAPL260101C00200000','order_type':'MARKET','env':'SIMULATE','acc_id':str(account)},''),
                       ({'session':'invalid'},'x'),({'trail_type':'invalid'},'x'),({'time_in_force':'invalid'},'x'),
                       ({'code':'BAD'},'x'),({'acc_id':'99'},'x'),({},'中'*22),({},123)]
                for accs,ack,lookup in replies_to_test:
                    replies={ProtoId.Trd_GetAccList:accs,ProtoId.Trd_PlaceOrder:ack,ProtoId.Trd_GetOrderList:lookup}
                    for changes,remark in cases:
                        order={**ticket,**changes}
                        old,new=(run(native,order,None,replies,remark) for native in (False,True))
                        assert old==new,(fmt,encrypted,changes,remark,old,new)
                        count+=1
    return count


class CommandProtocolTests(unittest.TestCase):
    @unittest.skipUnless(importlib.util.find_spec('moomoo'),'requires pinned SDK')
    def test_order_command_frames_and_uncertain_results(self):
        proc=subprocess.run([sys.executable,__file__,'replay'],capture_output=True,text=True,
                            env={**os.environ,'PYTHONPATH':os.pathsep.join(sys.path)})
        self.assertEqual(proc.returncode,0,proc.stderr)
        self.assertIn('1028 command replays',proc.stdout)


if __name__=='__main__' and 'replay' in sys.argv:
    print(replay(),'command replays')
