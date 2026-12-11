"""Run the chart and TLS trading services in one container, with shared fate."""
import signal
import subprocess
import sys
import threading


def commands():
    return [[sys.executable, '-m', 'app.transport', role] for role in ('chart','trade')]


def run(service_commands=None,shutdown_timeout=25):
    stop=threading.Event();children=[];result=0;previous={}
    def stopping(signum,frame):stop.set()
    for sig in (signal.SIGINT,signal.SIGTERM):previous[sig]=signal.signal(sig,stopping)
    try:
        for command in service_commands or commands():children.append(subprocess.Popen(command))
        while not stop.wait(.2):
            exited=next((p.returncode for p in children if p.poll() is not None),None)
            if exited is not None:
                result=exited if exited>0 else 1
                break
    finally:
        for child in children:
            if child.poll() is None:child.terminate()
        for child in children:
            try:child.wait(timeout=shutdown_timeout)
            except subprocess.TimeoutExpired:child.kill();child.wait()
        for sig,handler in previous.items():signal.signal(sig,handler)
    return result


if __name__=='__main__':sys.exit(run())
