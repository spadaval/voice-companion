"""Run only from live-linux. The virtual mic and speaker must be isolated."""
from array import array
import os
import select
from subprocess import Popen, PIPE, check_output, run
import sys
import time

# Coordinates relative to the 410px pill on the test display.
START, QUIT = 300, 381
MIC, SPEAKER, INTERRUPT, RESET, END = 213, 255, 297, 339, 381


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


def hear_reply(prompt, seconds):
    # Drain the monitor while the prompt plays so the pipe cannot fill with
    # silence and leave us measuring stale audio after the button click.
    with Popen(["parec", "-d", "speaker.monitor", "--format=s16le", "--rate=16000",
                "--channels=1", "--latency-msec=20"], stdout=PIPE, bufsize=0) as monitor:
        try:
            with Popen(["paplay", "-d", "tts", "--latency-msec=30", prompt]) as speech:
                deadline = time.monotonic() + 27
                heard = None
                remainder = b""
                while time.monotonic() < deadline:
                    if not select.select([monitor.stdout], [], [], 1)[0]:
                        continue
                    chunk = monitor.stdout.read(4096)
                    if not chunk:
                        raise RuntimeError("Audio monitor closed")
                    data = remainder + chunk
                    end = len(data) // 2 * 2
                    remainder = data[end:]
                    if heard is None and max(map(abs, array("h", data[:end])), default=0) > 500:
                        heard = time.monotonic()
                    if heard is not None and time.monotonic() - heard >= seconds:
                        if speech.wait(timeout=12):
                            raise RuntimeError("Synthetic speech failed")
                        return
                raise RuntimeError("No reply on the isolated speaker")
        finally:
            monitor.terminate()


def check_interruption(first):
    hear_reply(sys.argv[2], 2.5)
    click(INTERRUPT)
    silent = wait_for(True, False)
    visible("Interrupted .* Listening")
    if silent[0] != first[0]:
        raise RuntimeError("Interrupt replaced the mic")
    # Verify the quiet interval via stream events, including a speaker toggle.
    click(SPEAKER)
    click(SPEAKER)
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        if streams() != silent:
            raise RuntimeError("Audio devices changed before the next prompt")
        if select.select([changes.stdout], [], [], max(0, deadline-time.monotonic()))[0]:
            os.read(changes.stdout.fileno(), 65536)
    hear_reply(sys.argv[3], 2)
    resumed = wait_for(True, True)
    if resumed[0] != first[0]:
        raise RuntimeError("Resume replaced the mic")
    return resumed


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
        click(START)
        wait_for(True, True)
        visible("Listening")
        click(MIC)
        wait_for(False, True)
        visible("Muted")
        click(MIC)
        wait_for(True, True)
        click(SPEAKER)
        wait_for(True, False)
        visible("Listening .* Speaker off")
        click(SPEAKER)
        resumed = check_interruption(wait_for(True, True))
        click(MIC)
        wait_for(False, True)
        click(RESET)
        wait_for(False, True, previous=resumed)
        visible("Muted")
        click(MIC)
        wait_for(True, True, previous=resumed)
        visible("Listening")
        click(END)
        wait_for(False, False)
        visible("Voice")
        click(QUIT)
        if app.wait(timeout=5):
            raise RuntimeError("Unclean exit")
        print("Passed idle, start, mic, speaker, interrupt, audible follow-up, reset, end and quit")
    finally:
        changes.terminate()
        if app.poll() is None:
            app.terminate()
