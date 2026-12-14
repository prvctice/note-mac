"""Silent Link Audio interoperability test on macOS. Run after cargo fetch.
Build the exact pinned abl_link ABI with two discovery settings overridden
in temporary headers. Never join a running Live session or render to hardware.
"""
import os
from pathlib import Path
import secrets
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CARGO = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
SDK = next((CARGO / "registry/src").glob("*/rusty_link-0.4.9/link"))
ABI = SDK / "extensions/abl_link"
TEST = ROOT / "tests/link-audio"


def main():
    with tempfile.TemporaryDirectory(prefix="link-audio-") as folder:
        temp = Path(folder)
        # Refuse SDK drift. The test uses a loopback-only interface scanner
        # and a different group + port, even for apps running on this Mac.
        group = f"239.255.77.{1 + secrets.randbelow(253)}"
        port = str(49152 + secrets.randbelow(16000))
        for name, changes in [
            ("discovery/IpInterface.hpp", [("224.76.78.75", group), ("20808", port)]),
            ("platforms/asio/Context.hpp", [("return mScanIpIfAddrs();",
                'return {discovery::makeAddress("127.0.0.1")};')]),
        ]:
            rel = Path("ableton") / name
            content = (SDK / "include" / rel).read_text()
            for before, after in changes:
                if before not in content:
                    raise RuntimeError(f"Unexpected SDK header {name}")
                content = content.replace(before, after)
            (temp / rel).parent.mkdir(parents=True, exist_ok=True)
            (temp / rel).write_text(content)

        def run(*args):
            subprocess.run(args, cwd=temp, check=True, timeout=90)

        run("clang++", "-std=c++17", "-O1", "-DLINK_PLATFORM_UNIX=1",
            "-DLINK_PLATFORM_MACOSX=1", "-I", temp, "-I", SDK/"include",
            "-I", SDK/"modules/asio-standalone/asio/include", "-I", ABI/"include",
            "-c", ABI/"src/abl_link.cpp", "-o", "sdk.o")
        run("clang", "-std=c11", "-O1", "-I", ABI/"include",
            "-c", TEST/"receiver.c", "-o", "receiver.o")
        run("rustc", "--edition=2021", TEST/"sender.rs",
            "-C", "link-arg=sdk.o", "-C", "link-arg=receiver.o", "-l", "c++", "-o", "verify")
        run(temp/"verify")


if __name__ == "__main__":
    main()
