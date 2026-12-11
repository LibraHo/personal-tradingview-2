"""Durable, explicitly requested post-fill stops; never retry an ambiguous mutation."""
import json
import uuid
from nasmarket_scan_native import (
    pause_protections, protection_record, protection_tick, resume_protection, stop_config,
    stop_prices, verify_child_stop, verify_prior_stops,
)


class ProtectionMixin:
    def init_protection(self):
        store = self._log_store()
        if store is not None:
            store.recover_plans()
            return
        with self.db() as db:
            db.execute('CREATE TABLE IF NOT EXISTS protection (id TEXT PRIMARY KEY, data TEXT)')
            rows = db.execute('SELECT id,data FROM protection').fetchall()
            for row in rows:
                p = json.loads(row['data'])
                if p['state'] == 'WAITING':
                    p.update(state='PAUSED', message='服务已重启，请核对买单和止损后重新启用跟进')
                    db.execute('UPDATE protection SET data=? WHERE id=?', (json.dumps(p), row['id']))

    def save_protection(self, p, db=None):
        if db is not None:
            db.execute('INSERT OR REPLACE INTO protection VALUES (?,?)', (p['id'], json.dumps(p)))
            return
        store = self._log_store() if type(p['id']) is str else None
        if store is not None:
            store.save_plan(p['id'], json.dumps(p))
        else:
            with self.db() as conn:
                self.save_protection(p, conn)

    def protections(self, acc=None, env=None):
        store = self._log_store() if acc is None or type(acc) is str else None
        if store is not None:
            return store.plans(acc, env)
        with self.db() as db:
            rows = db.execute('SELECT data FROM protection ORDER BY rowid DESC').fetchall()
        return [p for row in rows if (p := json.loads(row[0])) and
                (acc is None or (p['acc_id'] == str(acc) and p['env'] == env))]

    def protection_record(self, op_id, owner, order):
        return protection_record(op_id, owner, order)

    def create_protection(self, op_id, owner, order, db):
        plan = self.protection_record(op_id, owner, order)
        if plan is not None:
            self.save_protection(plan, db)

    def pause_protections(self, message):
        pause_protections(self, message)

    def resume_protection(self, owner, plan_id):
        return resume_protection(self, owner, plan_id)

    def verify_prior_stops(self, children, broker_orders):
        if children:
            with self.db() as db:
                verify_prior_stops(children, broker_orders, db)

    def protection_tick(self):
        from .trading import ACTIVE
        protection_tick(self, ACTIVE, uuid.uuid4)
