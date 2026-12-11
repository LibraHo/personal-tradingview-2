"""Check market routing against V1 with local, independently instrumented quote providers."""
import importlib
import unittest
from unittest.mock import patch

from app import market_data as current
from test_order_preview_parity import legacy


class Feed:
    adjustments=('none','qfq')
    live_adjustments=('qfq',)
    bar_profiles={'qfq':{'labels':'regular','volume':'shares'}}
    bar_label='start'
    def __init__(self,name,events):
        self.source_id=name
        self.events=events
    def subscribe_bars(self,*_):
        raise AssertionError('only routing is exercised')
    def snapshots(self,codes):
        self.events.append((self.source_id,list(codes)))
        return [dict(symbol=x,price=1.5) for x in reversed(codes) if not x.endswith('SKIP')], self.source_id=='cn'


class MarketRoutingParity(unittest.TestCase):
    def test_configuration_provider_calls_and_responses(self):
        old=importlib.import_module(legacy().__package__+'.market_data')
        def replay(module,config):
            events=[]
            feeds={key:Feed(key,events) for key in ('opend','cn','us','eastmoney','live')}
            feeds['alias']=feeds['us']
            def resolve(path,_opend):
                events.append(('load',path))
                return Feed('us' if path=='fixture:duplicate' else 'fixture',events)
            with patch.object(module,'load_provider',side_effect=resolve):
                try:
                    routes=module.MarketRoutes('opend','qfq',config,feeds,lambda *_:None)
                except Exception as e:
                    return events,type(e).__name__,str(e)
            symbols=['US.ONE','SH.600000','US.SKIP','BJ.800000','US.ONE','SZ.000001']
            quotes=routes.snapshots(symbols)
            collected=[]
            for key in ('US','CN','bj.800000','US.ONE'):
                for period in (None,'5m','240m','1d'):
                    collected.append(routes.metadata(key,period))
            return (events,routes.identity,routes.route_identities(),[p.source_id for p in routes.configured_providers()],
                    collected,quotes,[(f.provider.source_id,c) for f,c in routes.batches(iter(symbols),'snapshots')])
        for config in (None,[],{'HK':{}},{'US':{'secret':1}},{'CN':[]},{'US':{'live':''}},
                       {},{'*':{'default':'alias'},'CN':{'default':'cn','limit_pool':'us'}},
                       {'US':{'default':'us','live':'live'},'CN':{'default':'cn','adjustment':'none'}},
                       {'US':{'history':'us','live':'fixture:duplicate'}},
                       {'US':{'history':'fixture:external','live':'fixture:external'}},
                       {'US':{'adjustment':'bad'}},{'US':{'history':4}}):
            with self.subTest(config=config):
                self.assertEqual(replay(current,config),replay(old,config))

    def test_live_compatibility_requires_matching_profiles_and_series_labels(self):
        old=importlib.import_module(legacy().__package__+'.market_data')
        for profile in (None,{}, {'qfq':{'labels':'regular','volume':'shares'}},{'qfq':'incompatible'}):
            for label in ('start','end',None):
                for effective in ('start','end'):
                    results=[]
                    for module in (old,current):
                        h,l,e=[Feed(name,[]) for name in ('history','live','eastmoney')]
                        if profile is None:
                            l.bar_profiles={}
                        else:
                            l.bar_profiles=profile
                        l.bar_label=label
                        l.time_label=lambda *_:effective
                        routes=module.MarketRoutes('h','qfq',{'US':{'live':'l'}},{'h':h,'l':l,'eastmoney':e},None)
                        results.append([routes.metadata('US.AAPL',p) for p in (None,'1m','1d')])
                    self.assertEqual(*results)


class SubscriptionParity(unittest.TestCase):
    def test_capacity_duplicates_provider_reconnect_idle_and_failure(self):
        old=importlib.import_module(legacy().__package__+'.market_data')
        def replay(module):
            events=[]
            timer=[100.0]
            class Source(Feed):
                subscribed=True
                fail_cancel=False
                healthy=True
                fail_subscribe=False
                def subscribe_bars(self,key,basis,emit):
                    events.append(('subscribe',key,basis))
                    if self.fail_subscribe: raise RuntimeError('subscription failed')
                    emit([dict(time=1,open=1,high=1.,low=1.,close=1.,volume=1)])
                    def cancel():
                        events.append(('cancel',key))
                        if self.fail_cancel: raise RuntimeError('cancel failed')
                    return cancel
                def is_subscribed(self,key):
                    events.append(('check',key));return self.subscribed
                def stream_healthy(self,key):
                    events.append(('healthy',key));return self.healthy
            us=Source('us',events);cn=Source('cn',events)
            routes=module.MarketRoutes('us','qfq',{'CN':{'default':'cn'}},{'us':us,'cn':cn,'eastmoney':cn},None)
            listeners={}
            streams=module.RoutedStreams(routes,lambda key,rows:events.append(('bars',key,rows)),listeners,2)
            a,b,c=(('US.ONE','5m','all'),('SH.600000','1m','regular'),('US.TWO','5m','all'))
            def record(fn,*args):
                try:value=fn(*args)
                except Exception as e:value=(type(e).__name__,str(e))
                events.append(('result',value,sorted(streams.active)))
            with patch.object(module.time,'monotonic',side_effect=lambda:timer[0]):
                record(streams.connected,a);record(streams.subscribe,a);record(streams.subscribe,a)
                record(streams.subscribe,b);record(streams.subscribe,c);record(streams.connected,b)
                us.healthy=False;record(streams.connected,a)
                us.subscribed=False;record(streams.subscribe,a)
                us.fail_subscribe=True;record(streams.subscribe,a);us.fail_subscribe=False
                record(streams.subscribe,a)
                listeners[b]=[1];timer[0]=164.999;record(streams.unsubscribe_unused)
                timer[0]=165;us.fail_cancel=True;record(streams.unsubscribe_unused);us.fail_cancel=False
                record(streams.unsubscribe_unused)
                cn.fail_cancel=True;record(streams.close);cn.fail_cancel=False;record(streams.close)
                record(streams.connected,b)
            return events
        self.assertEqual(replay(current),replay(old))


class ProviderHistoryParity(unittest.TestCase):
    def test_normalizes_whole_page_before_saving_or_publishing(self):
        old=importlib.import_module(legacy().__package__+'.market_data')
        key=('US.TEST','5m','regular')
        base=dict(time=1775000000,open='2',high=3,low=1,close=2.5,volume=17,turnover=None)
        class Quote(dict):
            pass
        def replay(module,case,operation):
            events=[]
            class History(Feed):
                def fetch_bars(self,key,days,end,basis):
                    events.append(('history',key,days,str(end),basis))
                    yield from case
                def subscribe_bars(self,key,basis,emit):
                    emit(iter(case));return lambda:None
            feed=module.MarketData(History('feed',events),'qfq',lambda k,rows:events.append(('save',k,rows)))
            with patch.object(module.time,'time',return_value=1700000000.25):
                try:
                    if operation=='history':result=feed.history(key,2)
                    elif operation=='opening':result=feed.opening_five(key[0],'2026-04-01')
                    else:
                        streams=module.ProviderStreams(feed,lambda k,rows:events.append(('stream',k,rows)),{},1)
                        result=streams.subscribe(key)
                except Exception as exc:
                    result=type(exc).__name__,str(exc)
            return events,result
        for case in ([],[base],[base,Quote(base)],[{**base,'fields':Quote(chip_cost_85=3)}],
                     [base,{**base,'time':0}],[base,{**base,'fields':{'bad.field':1}}]):
            for operation in ('history','opening','stream'):
                with self.subTest(case=case,operation=operation):
                    self.assertEqual(replay(current,case,operation),replay(old,case,operation))
