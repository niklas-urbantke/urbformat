#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Serves the interface with a mocked Tauri backend for browser tests.

Copies app/ui into a temporary folder, loads mock.js before the modules and
serves it on http://127.0.0.1:PORT/ until Ctrl+C. window.js reads the
platform from the user agent, so Linux-only parts show in a browser on Linux.

Usage:
    serve.py [--port 8765]
"""

import argparse
import functools
import http.server
import shutil
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
UI = ROOT / "app" / "ui"
MOCK = Path(__file__).with_name("mock.js")


def build(target: Path) -> None:
    shutil.copytree(UI, target, dirs_exist_ok=True)
    shutil.copy(MOCK, target / "mock.js")
    index = target / "index.html"
    html = index.read_text(encoding="utf-8")
    marker = '<script type="module"'
    if marker not in html:
        raise SystemExit("index.html has no module script to put the mock in front of")
    html = html.replace(marker, '<script src="mock.js"></script>\n  ' + marker, 1)
    index.write_text(html, encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--port", type=int, default=8765)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="urbformat-ui-") as folder:
        build(Path(folder))
        handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=folder)
        with http.server.ThreadingHTTPServer(("127.0.0.1", args.port), handler) as server:
            print(f"http://127.0.0.1:{args.port}/", flush=True)
            try:
                server.serve_forever()
            except KeyboardInterrupt:
                pass


if __name__ == "__main__":
    main()
