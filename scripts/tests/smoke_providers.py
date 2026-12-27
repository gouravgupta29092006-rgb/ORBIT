"""Opt-in public network smoke test. Uses a temporary database and isolated port."""

import json
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

from scripts.orbit import ENV, ROOT

HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def main() -> None:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 18080))
    (ROOT / "data").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "data") as directory:
        env = {k: v for k, v in ENV.items() if not k.startswith("ORBIT_")}
        env.update(
            {
                "ORBIT_CORE_BIND": "127.0.0.1:18080",
                "ORBIT_DB_PATH": str(Path(directory) / "live.sqlite3"),
                "ORBIT_MARKET_SYMBOLS": "BTCUSDT",
                "ORBIT_MARKET_INTERVALS": "1m",
                "ORBIT_MARKET_BACKFILL": "2",
                "ORBIT_MARKET_POLL_SECONDS": "30",
            }
        )
        with (Path(directory) / "core.log").open("w", encoding="utf-8") as log:
            process = subprocess.Popen(
                [str(ROOT / "target/debug/orbit-core.exe")],
                cwd=ROOT,
                env=env,
                stdout=log,
                stderr=subprocess.STDOUT,
            )
            try:
                health = {}
                for _ in range(90):
                    if process.poll() is not None:
                        raise RuntimeError(
                            "Core exited before the smoke test completed."
                        )
                    try:
                        with HTTP.open(
                            "http://127.0.0.1:18080/api/v1/markets/providers/health",
                            timeout=3,
                        ) as r:
                            health = {h["provider"]: h for h in json.load(r)["data"]}
                        if len(health) == 3 and all(
                            h["status"] == "connected" for h in health.values()
                        ):
                            break
                    except (OSError, urllib.error.URLError):
                        pass
                    time.sleep(1)
                print("Provider health:", json.dumps(health, indent=2))
                if len(health) != 3 or any(
                    h["status"] != "connected" for h in health.values()
                ):
                    raise RuntimeError("One or more live providers did not connect.")
                for provider in ["binance", "bybit", "solana"]:
                    with HTTP.open(
                        f"http://127.0.0.1:18080/api/v1/markets/tickers?provider={provider}",
                        timeout=5,
                    ) as r:
                        if not json.load(r)["data"]:
                            raise RuntimeError(
                                f"No live ticker returned for {provider}."
                            )
                print("Live provider ingestion and API checks passed.")
            finally:
                process.terminate()
                process.wait(timeout=15)


if __name__ == "__main__":
    main()
