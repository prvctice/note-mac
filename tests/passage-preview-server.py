"""Local-only Night Passage review; bounded writes to this scene's QA folder."""
from http.server import ThreadingHTTPServer, SimpleHTTPRequestHandler
from pathlib import Path
import os
ROOT=Path(__file__).resolve().parents[1]
os.chdir(ROOT)
class Handler(SimpleHTTPRequestHandler):
    def do_POST(self):
        name=self.path.rsplit('/',1)[-1]
        if not self.path.startswith('/__passage__/') or name not in ('idle.png','played.png','study.webm','report.json','metro.png','sodium.png','nocturne.png'):
            self.send_error(404);return
        size=int(self.headers.get('Content-Length','0'))
        if not 0<size<60_000_000:
            self.send_error(413);return
        out=ROOT/'artifacts/night-passage'/name
        out.parent.mkdir(parents=True,exist_ok=True)
        out.write_bytes(self.rfile.read(size))
        self.send_response(201);self.end_headers();self.wfile.write(b'Saved')
    def end_headers(self):
        self.send_header('Cache-Control','no-store');super().end_headers()
ThreadingHTTPServer(('127.0.0.1',8884),Handler).serve_forever()
