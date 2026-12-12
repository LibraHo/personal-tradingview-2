"""In-process broker for the TLS command replay. Only synthetic SIMULATE orders are accepted."""
import json
import os
from pathlib import Path

from test_trading import FakeBroker


class Paper(FakeBroker):
    source_id = 'tlsfixture'
    capabilities = ('trading',)

    def accounts(self):
        return [account for account in super().accounts() if account['trd_env'] == 'SIMULATE']

    def record(self, kind, order):
        assert order['env'] == 'SIMULATE'
        with Path(os.environ['BROKER_FIXTURE_ACTIONS']).open('a') as file:
            print(json.dumps([kind, {key: order.get(key) for key in
                                    ('action', 'code', 'qty', 'price', 'order_id', 'env')}]), file=file)

    def place(self, order, remark):
        self.record('place', order)
        self.fail = order['code'] == 'US.LOST'
        return super().place(order, remark)

    def modify(self, order, cancel=False):
        self.record('cancel' if cancel else 'modify', order)
        return super().modify(order, cancel)
