"""Run a command against a disposable Chrome profile and synthetic T3 MCP server."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from urllib.request import urlopen


def mcp():
    thread = dict(threadId="fixture-ci", title="CI", projectId="fixture", status="completed")
    run = dict(threadId="fixture-ci", runId="fixture-run", status="completed")
    operations = {
        "t3_project_list": dict(projects=[dict(id="fixture", title="Builds")]),
        "t3_thread_list": dict(threads=[thread]),
        "t3_thread_search": dict(matches=[thread]),
        "t3_thread_read": dict(thread=thread, items=[]),
        "t3_thread_send": dict(**run, delivery="started"),
        "t3_thread_launch": run,
        "t3_thread_wait": dict(**run, timedOut=False),
    }
    for line in sys.stdin:
        req = json.loads(line)
        if "id" not in req:
            continue
        method = req["method"]
        if method == "initialize":
            result = dict(protocolVersion=req["params"]["protocolVersion"], capabilities={"tools": {}},
                          serverInfo=dict(name="fixture", version="1"))
        elif method == "tools/list":
            result = dict(tools=[dict(name=k, description=k, inputSchema={"type": "object"})
                                 for k in operations])
        elif method == "tools/call":
            tool = req["params"]["name"]
            args = req["params"]["arguments"]
            if tool == "t3_thread_send":
                assert args["threadId"] == "fixture-ci"
                assert "205" in args["message"]
                # A pre-send read cannot reveal which browser tab was selected.
                # Both the prompt and the reply can have an agent author.
                def item(kind, text, run_id="fixture-run"):
                    return dict(type=kind, text=text, runId=run_id,
                                createdBy="agent", sourceThreadId="fixture-ci")

                operations["t3_thread_read"]["items"] = [
                    item("user_message", "Investigate this failure."),
                    item("assistant_message", "The missing test file was restored."),
                    # Neither a later steer nor a different run supplies the answer.
                    item("user_message", "Check the remaining files."),
                    item("assistant_message", "A separate run finished.", "other-run"),
                ]
            data = operations[tool]
            result = dict(content=[dict(type="text", text=json.dumps(data))], structuredContent=data)
        else:
            result = {}
        print(json.dumps(dict(jsonrpc="2.0", id=req["id"], result=result)), flush=True)


class Builds(BaseHTTPRequestHandler):
    def do_GET(self):
        build = "104" if self.path == "/104" else "205"
        html = f"""<title>Failed build {build}</title><h1>Build {build} failed</h1>
        Missing test file build_{build}.rs
        <input placeholder="Filter"><button onclick="this.innerText='Opened'">Details</button>"""
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(html.encode())

    def log_message(self, *args):
        pass


def run(tmp):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Builds)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    chrome = os.environ.get("CHROME", "google-chrome")
    profile = tmp / "chromium"
    proc = subprocess.Popen([chrome, "--headless", "--no-first-run", "--disable-background-networking",
                             "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0",
                             f"--user-data-dir={profile}", base + "/104"], stderr=subprocess.DEVNULL)
    try:
        portfile = profile / "DevToolsActivePort"
        deadline = time.monotonic() + 12
        while not portfile.exists() or len(portfile.read_text().splitlines()) < 2:
            if proc.poll() is not None or time.monotonic() >= deadline:
                raise RuntimeError("Chrome didn't open a debugging port")
            time.sleep(0.05)
        port = portfile.read_text().splitlines()[0]
        endpoint = f"http://127.0.0.1:{port}"
        from urllib.request import Request
        with urlopen(Request(f"{endpoint}/json/new?{base}/205", method="PUT")):
            pass
        while True:
            with urlopen(endpoint + "/json/list") as reply:
                if len([t for t in json.load(reply) if t["title"].startswith("Failed build")]) == 2:
                    break
            if time.monotonic() >= deadline:
                raise RuntimeError("Fixture tabs did not load")
            time.sleep(0.05)
        wrapper = tmp / "codex-fixture"
        config = {"command": sys.executable, "args": [str(Path(__file__).resolve()), "--mcp"]}
        cli = shutil.which("codex")
        if not cli:
            raise RuntimeError("Put the Codex CLI on PATH")
        args = [cli]
        for key, value in config.items():
            args.extend(["-c", f"mcp_servers.companion_test_fixture.{key}={json.dumps(value)}"])
        wrapper.write_text('#!/bin/sh\nexec ' + shlex.join(args) + ' "$@"\n')
        wrapper.chmod(0o700)
        settings = tmp / "LoRA" / "settings.json"
        settings.parent.mkdir()
        settings.write_text(json.dumps(dict(browser=True, browser_port=int(port), codex=str(wrapper))))
        env = dict(os.environ, XDG_CONFIG_HOME=str(tmp), FIXTURE_URL=base)
        subprocess.run(sys.argv[1:], check=True, env=env)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        server.shutdown()


if __name__ == "__main__":
    if sys.argv[1:] == ["--mcp"]:
        mcp()
    else:
        with tempfile.TemporaryDirectory() as tmp:
            run(Path(tmp))
