"""Check hot-plug on a QA-capable macOS NOTE bundle in a hard-muted session.

python3 scripts/test-desktop-midi-hotplug.py "/path/to/NOTE Preview.app"
The source runs outside NOTE. Creating it in-process can hide a stale CoreMIDI
device list when the first MIDI client is on a thread without a run loop.
"""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import time

TESTS = Path(__file__).resolve().parents[1] / "tests" / "desktop"


def next_command(folder, token, seq):
    try:
        state = json.loads((folder / "frontend.json").read_bytes())
    except (OSError, ValueError):
        return None
    event = state.get("hotplug") or (state.get("editWorkflow") or {}).get("hotplug")
    if event and event.get("token") == token and event.get("seq") == seq:
        return event
    return None


def exercise(exe, folder, mode):
    token = secrets.token_hex(6)
    cfg = dict(mode=mode, token=token, name="NOTE Hotplug QA " + token,
               uid=1300000000 + secrets.randbelow(100000000),
               next=1500000000 + secrets.randbelow(100000000))
    data = folder / "isolated"
    data.mkdir()
    (data / "settings.json").write_text(json.dumps(
        dict(schemaVersion=5, instrument="note-piano", countIn=0)))
    script = folder / "test.js"
    script.write_text((TESTS / "midi-hotplug.js").read_text().replace("__CONFIG__", json.dumps(cfg)))
    env = {k: v for k, v in os.environ.items() if not k.startswith("NOTE_")}
    env.update(TMPDIR=str(folder), NOTE_LIBRARY_DIR=str(data), NOTE_DESKTOP_DATA_DIR=str(data),
               NOTE_DESKTOP_QA_DIR=str(folder), NOTE_DESKTOP_SILENT="1", NOTE_DESKTOP_QA_AUTORUN="1",
               NOTE_DESKTOP_QA_FILM="midi-plug", NOTE_DESKTOP_QA_FILM_SCRIPT=str(script))
    helper = folder / "source"
    subprocess.run(["clang", "-framework", "CoreMIDI", "-framework", "CoreFoundation",
                    TESTS / "midi-hotplug.c", "-o", helper], check=True, env=env)
    with subprocess.Popen([helper, cfg["name"]], cwd=folder, env=env, text=True,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as source:
        if source.stdout.readline().strip() != "ready":
            raise RuntimeError("CoreMIDI fixture could not start")
        app = subprocess.Popen([exe], cwd=folder, env=env)
        seq = 1
        deadline = time.monotonic() + 80
        try:
            while app.poll() is None:
                if time.monotonic() > deadline:
                    raise TimeoutError("NOTE did not finish MIDI QA")
                event = next_command(folder, token, seq)
                if event:
                    cmd, arg = event["cmd"], event["arg"]
                    if cmd not in ("up", "down", "press", "release", "pedal", "offline", "replace"):
                        raise ValueError(cmd)
                    if type(arg) is not int or (cmd in ("up", "replace") and arg not in (cfg["uid"], cfg["next"])):
                        raise ValueError(arg)
                    source.stdin.write(f"{cmd} {arg}\n")
                    source.stdin.flush()
                    if not source.stdout.readline():
                        raise RuntimeError(f"CoreMIDI fixture failed on {cmd}")
                    seq += 1
                time.sleep(.01)
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=8)
        if app.returncode:
            raise RuntimeError(f"NOTE exited with {app.returncode}")
    result = json.loads((folder / "results.json").read_bytes())
    native = json.loads((folder / "native.json").read_bytes())
    device = native["device"]
    if not device["hardMuted"] or device["nonzeroOutputSamples"] or native["clock"]["callbackFault"]:
        raise RuntimeError("Audio output or callback fault during silent QA")
    if not native["success"] or not result["success"] or seq == 1:
        raise RuntimeError(result)
    print("PASS", mode, [(s["label"], s["ms"]) for s in result["stages"]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("mode", nargs="?", default="rapid",
                        choices=["rapid", "rapid-idle", "rescan", "offline"])
    args = parser.parse_args()
    exe = args.bundle.resolve() / "Contents/MacOS/note-desktop"
    if not exe.is_file():
        parser.error("Expected a NOTE app bundle")
    with tempfile.TemporaryDirectory(prefix="note-midi-hotplug-") as directory:
        exercise(exe, Path(directory), args.mode)
