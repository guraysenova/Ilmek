"""Run against a release unit-test executable. Requires Python 3, curl and openssl."""
import http.server
import json
import os
from pathlib import Path
import ssl
import subprocess
import sys
import tempfile
import threading


class Fixture(http.server.BaseHTTPRequestHandler):
    def respond(self, data, status=200):
        payload = json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        auth = self.headers.get("Authorization")
        if auth == "Bearer example-only":
            if self.path.startswith("/api/v4/projects?membership=true"):
                return self.respond([{"path_with_namespace": "studio/app"}])
            if self.path.startswith("/api/v4/projects/studio%2Fapp/merge_requests?"):
                return self.respond([{"iid": 3, "title": "Example"}])
        if auth == "Basic OmV4YW1wbGUtb25seQ==" and self.path.startswith("/team/_apis/wit/workitems?ids=1&"):
            return self.respond({"value": [{"id": 1, "fields": {"System.Title": "Task"}}]})
        self.respond({"error": auth}, 401)

    def do_POST(self):
        query = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path.startswith("/team/Project/_apis/wit/wiql?") and "@project" in query["query"]:
            return self.respond({"workItems": [{"id": 1}]})
        self.respond({}, 400)


def main(binary):
    with tempfile.TemporaryDirectory() as root, http.server.HTTPServer(("127.0.0.1", 0), Fixture) as server:
        cert = Path(root, "cert.pem")
        key = Path(root, "key.pem")
        conf = Path(root, "server.cnf")
        conf.write_text("""[req]
distinguished_name = dn
prompt = no
x509_extensions = ext
[dn]
CN = 127.0.0.1
[ext]
subjectAltName = IP:127.0.0.1
basicConstraints = critical, CA:TRUE
extendedKeyUsage = serverAuth
""")
        subprocess.run(["openssl", "req", "-new", "-x509", "-nodes", "-days", "1",
                        "-newkey", "rsa:2048", "-config", conf, "-keyout", key, "-out", cert],
                       check=True, capture_output=True)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(cert, key)
        server.socket = ctx.wrap_socket(server.socket, server_side=True)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            env = dict(os.environ, CURL_CA_BUNDLE=str(cert), NO_PROXY="127.0.0.1",
                       no_proxy="127.0.0.1", DASHBOARD_TEST_ORIGIN=f"https://127.0.0.1:{server.server_port}")
            subprocess.run([binary, "--ignored", "--exact", "providers::local_https_transport"],
                           check=True, env=env)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main(sys.argv[1])
