"""Exercise live song edits from an ordinary stdio client using an isolated NOTE QA bundle."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import select
import subprocess
import tempfile
import time
import zipfile
from contextlib import contextmanager


class Client:
    def __init__(self, process):
        self.process = process
        self.serial = 0

    def send(self, message):
        self.process.stdin.write(json.dumps(dict(jsonrpc="2.0", **message)) + "\n")
        self.process.stdin.flush()

    def request(self, method, params):
        self.serial += 1
        self.send(dict(id=self.serial, method=method, params=params))
        while select.select([self.process.stdout], [], [], 30)[0]:
            line = self.process.stdout.readline()
            assert line, "The MCP server exited before answering"
            reply = json.loads(line)
            if reply.get("id") == self.serial:
                assert "error" not in reply, reply
                return reply["result"]
        raise TimeoutError(method)

    def call(self, tool, expect_error=False, **arguments):
        reply = self.request("tools/call", dict(name=tool, arguments=arguments))
        assert reply["isError"] == expect_error, reply["content"][0]
        return reply["structuredContent"]


@contextmanager
def desktop(executable, env, client):
    process = subprocess.Popen([executable], env=env)
    try:
        deadline = time.monotonic() + 25
        while True:
            reply = client.request("tools/call", dict(name="get_song_arrangement", arguments={}))
            if not reply["isError"]:
                break
            assert process.poll() is None and time.monotonic() < deadline, reply["content"][0]
            time.sleep(.15)
        yield
    finally:
        # The write tool promises persistence before acknowledging an edit. Terminate
        # this disposable process without an extra GUI save to exercise that contract.
        process.terminate()
        process.wait(timeout=10)


def guard(read):
    return {key: read[key] for key in ("session", "song_id", "revision")}


def check_automation(client, directory):
    read = lambda: client.call("get_song_arrangement")
    before = read()
    original = before["automation"]
    assert not original
    end = before["beats"]
    curve = [[0, 1], [end / 2, .5], [end, 1]]
    write = lambda state, edit, **kw: client.call("edit_song_arrangement", **guard(state), action=edit, **kw)
    edit = dict(kind="volume", strip="track0", points=curve)
    result = write(before, edit)
    current = read()
    assert result["revision"] == current["revision"] and current["automation"]["track0"] == curve
    write(before, edit, expect_error=True)
    write(current, dict(kind="volume", strip="master", points=[[0, 2]]), expect_error=True)
    write(current, dict(kind="duck", strip="master", start=0, end=end + 1), expect_error=True)
    assert read()["revision"] == current["revision"]
    write(current, dict(kind="duck", strip="drums", start=0, end=end))
    live = read()
    assert len(live["automation"]["drums"]) == 4
    write(live, dict(kind="clear_volume", strip="drums"))
    source = read()
    assert "drums" not in source["automation"]
    receipt = client.call("sequence_song_copy", **guard(source), name="QA automated copy",
        output_directory=directory, bars=4,
        parts=[dict(track=0, start_bar=1, bars=1, source_layer=0)],
        automation=[dict(kind="fade_in", strip="master", start=0, end=4),
                    dict(kind="fade_out", strip="master", start=12, end=16)])
    with zipfile.ZipFile(receipt["path"]) as copy:
        song = json.loads(copy.read("song.json"))
    assert song["version"] == 8 and song["racks"]["volume"] == receipt["automation"]
    assert receipt["automation"]["master"] == [[0,0],[4,1],[12,1],[16,0]]
    assert read()["revision"] == source["revision"] and read()["automation"] == source["automation"]
    return source["automation"]


def check_master_export(client, directory):
    arrangement = client.call("get_song_arrangement")
    drums = client.call("get_song_drums")
    args = dict(guard(arrangement), name="QA master", output_directory=directory,
                target_lufs=-16, ceiling_dbtp=-1.5, mix=[dict(strip="drums", level_db=-2)])
    receipt = client.call("master_song_export", **args)
    path = Path(receipt["path"])
    assert path.parent.resolve() == Path(directory).resolve() and path.is_file(), receipt
    assert receipt["frames"] > 0 and receipt["integrated_lufs"] > -70, receipt
    # Decode the finished file. FFmpeg's independent R128 / true-peak meter
    # checks that the exported audio matches the numbers shown to the musician.
    measured = subprocess.run(["ffmpeg", "-nostats", "-hide_banner", "-i", str(path),
                               "-af", "ebur128=peak=true", "-f", "null", "-"],
                              check=True, capture_output=True, text=True).stderr.split("Summary:")[-1]
    loudness = float(re.search(r"\bI:\s*([-\d.]+) LUFS", measured)[1])
    peak = float(re.search(r"Peak:\s*([-\d.]+) dBFS", measured)[1])
    assert math.isclose(loudness, receipt["integrated_lufs"], abs_tol=0.5), (measured, receipt)
    assert math.isclose(peak, receipt["true_peak_dbtp"], abs_tol=0.3) and peak <= -1.4, (measured, receipt)
    original = path.read_bytes()
    duplicate = client.call("master_song_export", **args)
    assert Path(duplicate["path"]) != path and path.read_bytes() == original
    assert client.call("get_song_arrangement") == arrangement
    assert client.call("get_song_drums") == drums
    print(f"Master export verified at {loudness:.1f} LUFS and {peak:.1f} dBTP; repeat preserved the first WAV.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True, help="packaged NOTE QA.app")
    parser.add_argument("--reference", type=Path, required=True, help="local MP3 with drums")
    parser.add_argument("--start", type=float, help="downbeat in seconds, omit for automatic selection")
    parser.add_argument("--bpm", type=float, help="reference tempo, omit to estimate")
    args = parser.parse_args()
    if args.app.name != "NOTE QA.app":
        parser.error("use the QA bundle")
    binaries = args.app.resolve() / "Contents/MacOS"
    with tempfile.TemporaryDirectory(prefix="note-mcp-song-") as directory:
        env = dict(os.environ, NOTE_DESKTOP_DATA_DIR=directory, NOTE_DESKTOP_SILENT="1",
                   NOTE_LIBRARY_DIR=str(Path(directory) / "library"), NOTE_MCP_SCRATCH_DIR=str(Path(directory) / "scratch"))
        with subprocess.Popen([binaries / "note-mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              text=True, env=env) as server:
            client = Client(server)
            try:
                client.request("initialize", dict(protocolVersion="2025-06-18", capabilities={},
                                                  clientInfo=dict(name="song-integration-test", version="1")))
                client.send(dict(method="notifications/initialized"))
                options = {key: value for key, value in (("bpm", args.bpm), ("start_seconds", args.start)) if value is not None}
                analysis = client.call("analyze_drum_reference", path=str(args.reference.resolve()), bars=1, **options)
                assert analysis["startSource"] == ("estimated" if args.start is None else "provided"), analysis
                pattern = analysis["pattern"]
                assert pattern["length"] == 16 and pattern["hits"], analysis
                with desktop(binaries / "note-desktop", env, client):
                    blank = client.call("get_song_arrangement")
                    assert blank["note_count"] == 0, blank
                    client.call("edit_song_arrangement", **guard(blank), action=dict(kind="place", track=0,
                                at=0, notes=[dict(midi=62, beat=0, duration=1, velocity=.7)]))
                    notes = client.call("get_song_arrangement")
                    assert [n["midi"] for n in notes["notes"]] == [62], notes
                    client.call("edit_song_arrangement", **guard(notes), action=dict(kind="edit",
                                edits=[dict(id=notes["notes"][0]["id"], midi=65)]))
                    before = client.call("get_song_drums")
                    placed = client.call("put_song_drums", **guard(before), start_bar=2, pattern=pattern)
                    client.call("put_song_drums", **guard(before), start_bar=2, pattern=pattern, expect_error=True)
                    after = client.call("get_song_drums", slot=placed["slot"])
                    assert after["playable"] and after["chain"][1] == placed["slot"], after
                    want = sorted((h["voice"], h["step"]) for h in pattern["hits"])
                    stored = after["pattern"]
                    got = sorted((i, h["at"]) for i, lane in enumerate(stored["lanes"]) for h in lane.get("steps", []))
                    assert got == want, (got, want)
                    first = pattern["hits"][0]
                    client.call("edit_song_drum_steps", **guard(after), slot=placed["slot"],
                                changes=[dict(voice=first["voice"], step=first["step"], velocity=.37)])
                    revised = client.call("get_song_drums", slot=placed["slot"])
                    stored = revised["pattern"]
                    assert revised["chain"] == after["chain"] and len(revised["patterns"]) == len(after["patterns"])
                    assert any(hit["at"] == first["step"] and abs(hit["velocity"] - .37) < .001
                               for hit in stored["lanes"][first["voice"]]["steps"])
                    lanes = check_automation(client, directory)
                    check_master_export(client, directory)
                with desktop(binaries / "note-desktop", env, client):
                    recovered = client.call("get_song_drums", slot=placed["slot"])
                    assert recovered["pattern"] == stored and recovered["chain"] == after["chain"], recovered
                    assert recovered["session"] != after["session"]
                    previous_session = dict(guard(recovered), session=after["session"])
                    client.call("put_song_drums", **previous_session, pattern=pattern, expect_error=True)
                    arrangement = client.call("get_song_arrangement")
                    assert [n["midi"] for n in arrangement["notes"]] == [65], arrangement
                    assert arrangement["automation"] == lanes
                print(f"Passed: {len(want)} MP3-derived hits from {analysis['startSeconds']:.2f}s at {analysis['bpm']:.1f} BPM placed at bar 2, MIDI note insertion and edit, stale writes refused, both edits present after restart.")
            finally:
                server.stdin.close()


if __name__ == "__main__":
    main()
