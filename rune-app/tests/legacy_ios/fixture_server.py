"""A simulator fixture server that records successful use of the invented credential."""

from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import sys


class FixtureServer(BaseHTTPRequestHandler):
    def log_message(self, _format, *args):
        pass

    def do_GET(self):
        if self.headers.get("Authorization") != "Bearer invented-simulator-token":
            self.send_error(401)
            return
        Path(sys.argv[1]).touch()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"{}")

    def setup(self):
        super().setup()
        self.connection.settimeout(2)


with HTTPServer(("127.0.0.1", 4141), FixtureServer) as server:
    server.serve_forever()
