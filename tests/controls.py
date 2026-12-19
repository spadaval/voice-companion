"""Run only from live-linux. The virtual mic and speaker must be isolated."""
from array import array
import os
import select
from subprocess import Popen, PIPE, check_output, run
import sys
import time


def devices(kind):
    return [line.split() for line in check_output(
        ["pactl", "list", "short", kind], text=True).splitlines()]


def streams():
    capture = {r[0] for r in devices("source-outputs") if r[1] == mic}
    playback = {r[0] for r in devices("sink-inputs") if r[1] == speaker}
    return capture, playback


def wait_for(mic_on, speaker_on, *, previous=None):
    deadline = time.monotonic() + 27
    while time.monotonic() < deadline:
        current = streams()
        if tuple(map(bool, current)) == (mic_on, speaker_on):
            if previous is None or all(a.isdisjoint(b) for a, b in zip(previous, current)):
                return current
        if app.poll() is not None:
            raise RuntimeError("Voice companion exited early")
        # Wait for the audio server to report stream creation/removal.
        if select.select([changes.stdout], [], [], max(0, deadline-time.monotonic()))[0]:
            os.read(changes.stdout.fileno(), 65536)
    raise RuntimeError(f"Expected mic={mic_on}, speaker={speaker_on}, observed {streams()}")


def visible(title):
    # Streams can open before the pill has replaced the Cancel button.
    check_output(["xdotool", "search", "--sync", "--onlyvisible", "--name",
                  "^Voice Companion .* " + title], timeout=28)


def click(x):
    run(["xdotool", "mousemove", "--window", window, str(x), "29",
         "click", "1", "mousemove", "0", "0"], check=True)


def hear_reply():
    with Popen(["parec", "-d", "speaker.monitor", "--format=s16le", "--rate=16000",
                "--channels=1", "--latency-msec=20"], stdout=PIPE, bufsize=0) as monitor:
        try:
            run(["paplay", "-d", "tts", "--latency-msec=30", sys.argv[2]], check=True, timeout=12)
            deadline = time.monotonic() + 18
            while time.monotonic() < deadline:
                if select.select([monitor.stdout], [], [], 1)[0]:
                    data = monitor.stdout.read(4096)
                    if len(data) >= 2 and max(map(abs, array("h", data[:len(data)//2*2]))) > 500:
                        return
            raise RuntimeError("No audio arrived on the isolated speaker")
        finally:
            monitor.terminate()


sources = {r[1]: r[0] for r in devices("sources")}
sinks = {r[1]: r[0] for r in devices("sinks")}
if set(sources) != {"synthetic", "tts.monitor", "speaker.monitor"} or set(sinks) != {"tts","speaker"}:
    raise RuntimeError("Refusing to start with non-test audio devices")
mic, speaker = sources["synthetic"], sinks["speaker"]
with Popen(["pactl", "subscribe"], stdout=PIPE) as changes, Popen([sys.argv[1]]) as app:
    try:
        window = check_output(["xdotool", "search", "--sync", "--onlyvisible", "--class",
                               "dev.voice.companion"], text=True, timeout=10).splitlines()[0]
        if any(streams()):
            raise RuntimeError("Idle device open")
        visible("Voice")
        click(258)
        wait_for(True, True)
        visible("Listening")
        click(213)
        wait_for(False, True)
        visible("Muted")
        click(213)
        wait_for(True, True)
        click(255)
        wait_for(True, False)
        visible("Listening .* Speaker off")
        click(255)
        first = wait_for(True, True)
        hear_reply()
        click(213)
        wait_for(False, True)
        click(297)
        wait_for(False, True, previous=first)
        visible("Muted")
        click(213)
        wait_for(True, True, previous=first)
        visible("Listening")
        click(339)
        wait_for(False, False)
        visible("Voice")
        click(339)
        if app.wait(timeout=5):
            raise RuntimeError("Unclean exit")
        print("Passed idle, start, mic, speaker, audible response, interrupt, end and quit")
    finally:
        changes.terminate()
        if app.poll() is None:
            app.terminate()
