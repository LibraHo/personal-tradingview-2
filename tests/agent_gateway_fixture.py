"""Local OpenClaw gateway used by the client and ledger integration tests."""
import ssl
import subprocess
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


def local_certificate(root):
    def openssl(*args):
        subprocess.run(['openssl',*args],cwd=root,check=True,capture_output=True)
    openssl('req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=Test issuer',
            '-addext','basicConstraints=critical,CA:TRUE','-addext','keyUsage=critical,keyCertSign,cRLSign',
            '-keyout','ca.key','-out','ca.pem')
    openssl('req','-new','-newkey','rsa:2048','-nodes','-subj','/CN=private-gateway','-keyout','key','-out','req')
    (root/'extensions').write_text('basicConstraints=critical,CA:FALSE\nsubjectAltName=IP:127.0.0.1\n'
                                   'keyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n')
    openssl('x509','-req','-in','req','-CA','ca.pem','-CAkey','ca.key','-CAcreateserial','-days','1',
            '-extfile','extensions','-out','cert')
    tls=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(root/'cert',root/'key')
    return tls
