"""Replay ticket preset changes against the same frozen trade engine used by CI."""
import json
import tempfile
import unittest
from pathlib import Path

from app import trading
from test_order_preview_parity import legacy
from test_trading import FakeBroker


class PresetParity(unittest.TestCase):
    def replay(self, module, path):
        engine = module.TradeEngine(path, FakeBroker())
        engine.max_shares = 150
        results = []
        plan = dict(name='默认 💹', qty='10', percent='2.5', mode='STOP_LIMIT', tolerance=.01)
        base = dict(quantities=['10', 150], stops=['2.50'], templates=[plan], option_quantities=[100, '3'])
        values = [None, base, {'quantities':[17],'stops':[5]}, {}, [], False]
        for field, samples in [
            ('quantities', ([],{},[1]*7,[150],[151],[True],[1.1],['0.00'],['NaN'],['1e-999'])),
            ('stops', ([],[1]*6,[100],[99.999], ['not a price'],[1e-6])),
            ('templates', ({},[plan]*9,[{}],[dict(plan,qty=151)],[dict(plan,qty=1.25)], [dict(plan,name='')])),
            ('option_quantities', (None,[],[2]*7,[101],[100],['3.00'],[2.5],[False],[1000]))]:
            values.extend({**base,field:value} for value in samples)

        def take(value):
            try:
                result = ('ok',json.dumps(engine.preferences(value),ensure_ascii=True))
            except Exception as e:
                result = (type(e).__name__,str(e))
            with engine.db() as db:
                row = db.execute("SELECT value FROM preferences WHERE key='presets'").fetchone()
            results.append((result, None if row is None else row[0]))

        for value in values:
            take(value)
        with engine.db() as db:
            db.execute('UPDATE preferences SET value=?', (json.dumps({'option_quantities':[3,7]}).encode('utf-16'),))
        take(None)
        take({'quantities':[1],'stops':[2]})
        with engine.db() as db:
            db.execute("CREATE TRIGGER invalid BEFORE INSERT ON preferences BEGIN SELECT RAISE(ABORT,'blocked'); END")
        take(base)
        # A broken historic record is read before any write, including explicit new option quantities.
        with engine.db() as db:
            db.execute('DROP TRIGGER invalid')
            db.execute("UPDATE preferences SET value='broken'")
        take(None)
        take(base)
        return results

    def test_validation_defaults_and_persistence(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            expected = self.replay(legacy(),path/'v1.db')
            actual = self.replay(trading,path/'v2.db')
            for i,(old,new) in enumerate(zip(expected,actual,strict=True)):
                with self.subTest(step=i):
                    self.assertEqual(old,new)
