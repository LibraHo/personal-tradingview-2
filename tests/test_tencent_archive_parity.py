"""Read the same versioned archive files in V1 and V2, including historic Shanghai time."""
import importlib
import json
import os
from datetime import date
from pathlib import Path
import tempfile
import unittest

from app import tencent_archive
from test_order_preview_parity import legacy


class TencentArchiveParity(unittest.TestCase):
    def test_history_and_coverage(self):
        old=importlib.import_module(legacy().__package__+'.tencent_archive')
        base=['2026-11-19','10.5',12,13,9.5,87.5]
        def observe(fn):
            try:
                return ('ok',fn())
            except Exception as e:
                return type(e).__name__,str(e)

        with tempfile.TemporaryDirectory() as tmp:
            providers=[module.TencentArchive(tmp) for module in (old,tencent_archive)]
            def check(symbol, day, days):
                def replay(p):
                    return (observe(lambda:p.history_status(symbol)), observe(lambda:p._rows(symbol)),
                            observe(lambda:json.dumps(p.fetch_bars((symbol,'1d','regular'),days,day,'none'))))
                self.assertEqual(replay(providers[0]),replay(providers[1]))
            epochs=['0001-01-10','1900-01-08','1948-05-03','1991-06-03','2000-06-30','2024-W01-1',
                    '20241129','2037-03-03','2065-01-01','9999-12-30']
            archive={'raw':[[[d,*base[1:]] for d in epochs[::-1]],[['2000-06-30',*base[1:]]]]}
            for s in ['SH.600099','SH.688006','SZ.300123']:
                f=Path(tmp)/(s.replace('.','').lower()+'.json')
                f.write_text(json.dumps(archive),encoding='utf-8')
                for day in [date.fromisoformat(d) for d in epochs]:
                    for width in [0,1,7]:
                        check(s,day,width)
            file=Path(tmp)/'sh600099.json'
            cases=[{}, {'raw':[]},{'raw':None},{'raw':[{}]},{'raw':[[[1]]]},{'raw':[[['x',*base[1:]]]]},
                   {'raw':[[['2026-02-30',*base[1:]]]]},{'raw':[[[False,*base[1:]]]]},
                   {'raw':[[base],[base[:-1]+[89]]]}, {'raw':[[base,base]]}]
            for index,value in [(1,'NaN'),(1,None),(1,'wrong'),(2,15),(3,8),(4,0),(4,-1),(5,None),
                                (5,''),(5,-0.0),(5,-1),(5,'inf'),(5,'err'),(5,True)]:
                changed=list(base); changed[index]=value
                cases.append({'raw':[[changed]]})
            for n,case in enumerate(cases):
                file.write_text(json.dumps(case),encoding='utf-8')
                os.utime(file,ns=(1700000000000000000+n,)*2)
                with self.subTest(case=n):
                    check('SH.600099',date(2026,11,19),3)
            file.write_text('{bad',encoding='utf-8')
            check('SH.600099',date(2026,11,19),0)
            for sym in ['SH.600098','SH.000001','US.X']:
                check(sym,date(2026,11,19),1)
