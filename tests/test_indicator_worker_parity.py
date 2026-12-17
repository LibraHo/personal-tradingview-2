"""Run V1 and Rust-supervised indicator interpreters only on synthetic quote histories."""
import importlib
import json
import os
from pathlib import Path
import sys
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from app import main
from test_order_preview_parity import legacy
from test_python_indicator import sample_bars


class WorkerParity(unittest.TestCase):
    def test_projection_validation_and_subprocess_outputs(self):
        # Populate standard library bytecode before the V1 worker applies its
        # zero-byte file limit. A cold, writable Python install can hit SIGXFSZ.
        subprocess.run([sys.executable,'-I','-S','-c','import ast, math, re, json, statistics'],check=True)
        old=importlib.import_module(legacy().__package__+'.main')
        bars=sample_bars()
        big=[{**bars[i%len(bars)],'time':i,'close':8.25+i/13} for i in range(2200)]
        cases=[
            ('result = C - O',bars,{}),
            ('result = {"均线": EMA(C, PARAMS["n"]), "前收": REF(C, 1)}',big,{'n':3}),
            ('result = [x * 0.5 for x in V]',bars,{}),
            ('result = [x * 0.5 for x in V]',[{**bars[0],'volume':None}],{}),
            ('result = C / 0',bars,{}),
            ('result = [1]',bars,{}),
            ('result = C',bars,{'n':True}),
            ('result = [None for x in C]',[],{}),
        ]
        def execute(module,case):
            try: return 'ok',module.run_python_indicator(*case)
            except (ValueError,SyntaxError,KeyError) as exc: return type(exc).__name__,str(exc)
        with patch.object(main,'indicator_worker',wraps=main.indicator_worker) as native:
            for case in cases:
                with self.subTest(code=case[0]):
                    self.assertEqual(execute(old,case),execute(main,case))
            self.assertGreaterEqual(native.call_count,5)

    @unittest.skipUnless(os.name=='posix','resource limits are a POSIX feature')
    def test_process_flags_limits_pipes_timeout_and_exit(self):
        with tempfile.TemporaryDirectory() as directory:
            worker=Path(directory)/'fixture.py'
            worker.write_text(
                'import json, os, resource, sys\n'
                'limits = [resource.getrlimit(k) for k in [resource.RLIMIT_AS,resource.RLIMIT_CPU,resource.RLIMIT_FSIZE]]\n'
                'print(json.dumps([sys.flags.isolated, sys.flags.no_site, os.getcwd(), os.getenv("INDICATOR_TEST_PARENT"), limits, "x"*150000]))\n'
                'sys.stdin.buffer.read()\n')
            data=b' ' * 180000
            with patch.dict(os.environ,INDICATOR_TEST_PARENT='synthetic'):
                flags=json.loads(main.indicator_worker(sys.executable,worker,data))
            self.assertEqual(flags,[1,1,'/',None,[[128*1024*1024]*2,[2,2],[0,0]],'x'*150000])
            worker.write_text('import time\ntime.sleep(30)\n')
            with self.assertRaisesRegex(ValueError,'运行超时（3 秒）'):
                main.indicator_worker(sys.executable,worker,data)
            worker.write_text('import sys\nsys.exit(2)\n')
            with self.assertRaisesRegex(ValueError,'进程异常或达到资源限制'):
                main.indicator_worker(sys.executable,worker,data)
            worker.write_text('print("ok")\n')
            self.assertEqual(main.indicator_worker(sys.executable,worker,data),b'ok\n')
