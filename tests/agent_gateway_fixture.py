"""Local OpenClaw gateway used by the client and ledger integration tests."""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread


@contextmanager
def gateway(tls=None):
    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            content = self.rfile.read(int(self.headers['content-length']))
            self.server.received.append((self.path, self.headers, content))
            status, headers, body = self.server.reply
            self.send_response(status)
            for name, value in headers.items():
                self.send_header(name, value)
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(('127.0.0.1', 0), Handler) as service:
        if tls:
            service.socket = tls.wrap_socket(service.socket, server_side=True)
        service.url = f'{"https" if tls else "http"}://127.0.0.1:{service.server_port}'
        service.received = []
        service.reply = (200, {}, b'{}')
        worker = Thread(target=service.serve_forever, kwargs={'poll_interval': .01}, daemon=True)
        worker.start()
        try:
            yield service
        finally:
            service.shutdown()
            worker.join()
