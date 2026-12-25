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
        path = self.path.split("?")[0]
        if path in ("/api/v1/repos/studio/app/releases", "/api/v4/projects/studio%2Fapp/releases"):
            return self.respond([])
        if path == "/api/v1/repos/studio/app/actions/runs":
            return self.respond({"workflow_runs": [{"id": 41, "head_sha": "abc", "head_branch": "v1.2.3", "status": "cancelled"}]})
        if path == "/api/v4/projects/studio%2Fapp/pipelines":
            return self.respond([{"id": 42, "sha": "abc", "ref": "v1.2.3", "status": "canceled"}])
        if path == "/studio/_apis/build/builds":
            return self.respond({"value": [{"id": 43, "repository": {"name": "app"}, "definition": {"id": 91},
                                           "sourceBranch": "refs/tags/v1.2.3", "sourceVersion": "abc", "result": "canceled"}]})
        if path == "/rest/api/latest/projects/studio/repos/app/commits/abc/builds":
            return self.respond({"values": [{"key": "test", "state": "SUCCESSFUL"}]})
        if auth == "Bearer example-only":
            if self.path == "/api/v3/repos/studio/app/releases":
                return self.respond([{"id": 31, "tag_name": "v1.2.3", "draft": True, "body": "Draft"}])
            if self.path.startswith("/api/v3/repos/studio/app/actions/runs?"):
                return self.respond({"workflow_runs": [
                    {"id": i, "name": "Build", "head_branch": ref, "head_sha": "abc",
                     "status": "completed", "conclusion": state}
                    for i, ref, state in [(7, "main", "success"), (8, "v1.2.3", "cancelled"),
                                          (9, "v1.2.3", "failure")]]})
            if self.path.startswith("/api/v4/projects?membership=true"):
                return self.respond([{"path_with_namespace": "studio/app"}])
            if self.path.startswith("/api/v4/projects/studio%2Fapp/merge_requests?"):
                return self.respond([{"iid": 3, "title": "Example"}])
        if auth == "Basic OmV4YW1wbGUtb25seQ==" and self.path.startswith("/team/_apis/wit/workitems?ids=1&"):
            return self.respond({"value": [{"id": 1, "fields": {"System.Title": "Task"}}]})
        self.respond({"error": auth}, 401)

    def do_POST(self):
        if self.path in ("/api/v1/repos/studio/app/actions/runs/41/rerun",
                         "/api/v4/projects/studio%2Fapp/pipelines/42/retry"):
            return self.respond({})
        if self.path in ("/api/v3/repos/studio/app/actions/runs/8/rerun",
                         "/api/v3/repos/studio/app/actions/runs/9/rerun-failed-jobs"):
            self.send_response(201)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        query = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/studio/_apis/build/builds?api-version=7.1" and query["definition"]["id"] == 91 and query["sourceVersion"] == "abc":
            return self.respond({})
        if self.path == "/api/v4/projects/studio%2Fapp/releases" and query["description"] == "Release":
            return self.respond({})
        if self.path.startswith("/team/Project/_apis/wit/wiql?") and "@project" in query["query"]:
            return self.respond({"workItems": [{"id": 1}]})
        self.respond({}, 400)

    def do_PATCH(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if (self.path == "/api/v3/repos/studio/app/releases/31" and
                body["body"] == "Reviewed\nnotes" and not body["draft"]):
            return self.respond({"id": 31})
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
