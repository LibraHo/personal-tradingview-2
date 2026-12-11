"""Small durable monitor registry. Trading arms deliberately live only in RAM."""
import json
import os
import sqlite3
import time
import uuid
from contextlib import contextmanager
from .strategy_rules import validate_strategy


_native_store = None
if os.getenv('NAS_MARKET_RUST_STRATEGY_STORE', '1') != '0':
    try:
        from nasmarket_scan_native import StrategyDatabase, bind_sqlite
        bind_sqlite()
        _native_store = StrategyDatabase
    except (ImportError, OSError):
        pass


class StrategyStore:
    def __init__(self,path):
        self.path=str(path);self.arms={}
        from .native_cache import database_error
        self._native = _native_store(self.path, database_error) if _native_store else None
        if self._native is not None:
            return
        with self.db() as db:
            db.execute('CREATE TABLE IF NOT EXISTS strategies(id TEXT PRIMARY KEY,config TEXT,enabled INTEGER,last_bar INTEGER,status TEXT,revision INTEGER,updated REAL)')
            db.execute('CREATE TABLE IF NOT EXISTS strategy_events(id INTEGER PRIMARY KEY AUTOINCREMENT,strategy_id TEXT,created REAL,kind TEXT,message TEXT,detail TEXT)')

    @contextmanager
    def db(self):
        db=sqlite3.connect(self.path,timeout=5);db.row_factory=sqlite3.Row
        try:
            with db:yield db
        finally:db.close()

    def _driver(self, sid, *values):
        # sqlite3 can register an application-specific converter for each parameter type.
        if self._native and type(sid) is str and all(type(v) in (str,int,float) and
                (type(v) is not int or -(1 << 63) <= v < (1 << 63)) and
                (type(v), sqlite3.PrepareProtocol) not in sqlite3.adapters for v in (sid,*values)):
            return self._native

    def revoke(self,sid):
        arm=self.arms.pop(sid,None)
        if arm:arm["cancelled"]=True

    def disarm_all(self):
        for sid in list(self.arms):self.disarm(sid)

    def get(self,sid):
        driver = self._driver(sid)
        rows = driver.records('get',sid) if driver else NotImplemented
        if rows is NotImplemented:
            with self.db() as db:r=db.execute('SELECT * FROM strategies WHERE id=?',(sid,)).fetchone()
        else:
            r = rows[0] if rows else None
        if not r:raise ValueError('策略不存在')
        arm=self.arms.get(sid)
        if arm and arm['expires']<=time.time():self.revoke(sid);arm=None
        return {**dict(r),'enabled':bool(r['enabled']),'config':json.loads(r['config']),
                'arm':{k:v for k,v in arm.items() if k!='owner'} if arm else None}

    def list(self):
        rows = self._native.records('ids') if self._native else NotImplemented
        if rows is NotImplemented:
            with self.db() as db:ids=[r[0] for r in db.execute('SELECT id FROM strategies ORDER BY updated DESC')]
        else:
            ids = [r['id'] for r in rows]
        return [self.get(sid) for sid in ids]

    def save(self,raw):
        cfg=validate_strategy(raw)
        sid=raw.get('id')
        new = not sid
        if sid:self.get(sid)
        else:
            if len(self.list())>=16:raise ValueError('最多保存 16 个策略')
            sid=uuid.uuid4().hex
        self.revoke(sid)
        updated = time.time()
        payload = json.dumps(cfg,ensure_ascii=False)
        driver = self._driver(sid,payload,updated)
        if driver:
            if not driver.save(sid,payload,updated,new):
                raise ValueError('最多保存 16 个策略')
            return self.get(sid)
        with self.db() as db:
            db.execute('INSERT INTO strategies VALUES(?,?,0,0,?,1,?) ON CONFLICT(id) DO UPDATE SET config=excluded.config,enabled=0,last_bar=0,status=excluded.status,revision=revision+1,updated=excluded.updated',
                       (sid,payload,'已保存 · 未监控',updated))
        return self.get(sid)

    def start(self,sid,enabled,baseline=None):
        self.get(sid);self.revoke(sid)
        if enabled and sum(x['enabled'] for x in self.list() if x['id']!=sid)>=8:raise ValueError('最多同时运行 8 个监控')
        value = int(enabled)
        stamp = baseline['bar_time'] if enabled and baseline else 0
        updated = time.time()
        driver = self._driver(sid,value,stamp,updated)
        if driver:
            if not driver.start(sid,value,stamp,updated):
                raise ValueError('最多同时运行 8 个监控')
            return self.get(sid)
        with self.db() as db:
            db.execute('UPDATE strategies SET enabled=?,last_bar=?,status=?,revision=revision+1,updated=? WHERE id=?',
                       (value,stamp,'监控中 · 仅记录信号' if enabled else '已暂停',updated,sid))
        return self.get(sid)

    def delete(self,sid):
        self.get(sid);self.revoke(sid)
        driver = self._driver(sid)
        if driver:
            return driver.delete(sid)
        with self.db() as db:
            db.execute('DELETE FROM strategies WHERE id=?',(sid,));db.execute('DELETE FROM strategy_events WHERE strategy_id=?',(sid,))

    def event(self,sid,kind,message,detail=None):
        now = time.time()
        payload = json.dumps(detail or {},ensure_ascii=False)
        driver = self._driver(sid,now,kind,message,payload)
        if driver and type(kind) is str and type(message) is str:
            return driver.event(sid,now,kind,message,payload)
        with self.db() as db:
            db.execute('INSERT INTO strategy_events(strategy_id,created,kind,message,detail) VALUES(?,?,?,?,?)',
                       (sid,now,kind,message,payload))
            db.execute('DELETE FROM strategy_events WHERE id NOT IN (SELECT id FROM strategy_events ORDER BY id DESC LIMIT 1000)')
            db.execute('UPDATE strategies SET status=? WHERE id=?',(message,sid))

    def events(self,sid):
        self.get(sid)
        driver = self._driver(sid)
        rows = driver.records('events',sid) if driver else NotImplemented
        if rows is NotImplemented:
            with self.db() as db:rows=db.execute('SELECT * FROM strategy_events WHERE strategy_id=? ORDER BY id DESC LIMIT 50',(sid,)).fetchall()
        return [{**dict(r),'detail':json.loads(r['detail'])} for r in rows]

    def claim(self,sid,bar_time,missed=False,revision=None):
        args = (sid,bar_time) if revision is None else (sid,bar_time,revision)
        driver = self._driver(*args)
        if driver:
            skipped = (time.time(),json.dumps({'bar_time':bar_time},ensure_ascii=False)) if missed else None
            if skipped is None or self._driver(sid,*skipped):
                return driver.claim(sid,bar_time,revision,skipped)
        with self.db() as db:
            sql='UPDATE strategies SET last_bar=? WHERE id=? AND enabled=1 AND last_bar<?'
            args=[bar_time,sid,bar_time]
            if revision is not None:sql+=' AND revision=?';args.append(revision)
            changed=db.execute(sql,args).rowcount
        if changed and missed:self.event(sid,'SKIPPED','已跳过断线期间的历史信号，不补单',{'bar_time':bar_time})
        return bool(changed)

    def arm(self,sid,owner,acc,env,expires):
        if not self.get(sid)['enabled']:raise ValueError('请先启动监控')
        self.arms[sid]={'owner':owner,'acc_id':acc,'env':env,'expires':expires,'executions':0}
        self.event(sid,'ARMED','已启用限时自动执行；关闭网页仍继续，至授权到期')

    def disarm(self,sid):
        self.get(sid);self.revoke(sid);self.event(sid,'DISARMED','自动执行已关闭，继续仅监控')
