#!/usr/bin/env python3
r"""play.py VIDEO... --program NAME=COMMAND... : what playing a video costs, on a compositor of its own.

    # the build before and after, and Qt, on a machine with a GPU
    cargo build --release -p dux-qt-runtime          # once here, and once from `main` in another folder
    tests/video/play.py --make /tmp/videos             # H.264, HEVC, VP9 and AV1, as far as there are encoders
    tests/video/play.py --gpu /tmp/videos/* \
        --program "before=$OLD/target/release/dux-qt-runtime -p" \
        --program "after=target/release/dux-qt-runtime -p" \
        --program "Qt=QT_QPA_PLATFORM=wayland qml6"

COMMAND gets play.qml after it, with the video in it. NAME=value in front of it is its environment. For each program and
video: seconds of the processor per second of playing, frames per second that reached the compositor, and the memory
that the program has to itself, without that of the GPU. The frames are counted in a run of their own, as writing down
the protocol takes time too. That run also tells the decoder and what it hands to the program: `memory:DMABuf` with NV12
and a modifier went without the processor, RGBA didn't. Then come all complaints about pictures that were refused.

It needs what ../soak/README.md says: sway, dbus-daemon, pipewire and wireplumber, whose settings and sockets are all in
one folder below /tmp. For decoding on the GPU, GStreamer needs its `va` plugin (gst-inspect-1.0 vah264dec), 1.24 or
newer, and the user has to be allowed to open /dev/dri/renderD*. Qt brings its own decoders and
takes NVIDIA's where /dev/nvidia0 can be opened, also with software drawing: give it
QT_FFMPEG_DECODING_HW_DEVICE_TYPES=none to compare processors. Nothing is installed or changed. With two GPUs, say
which with WLR_RENDER_DRM_DEVICE=/dev/dri/renderD129."""
import argparse
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).parent.parent / "soak"))
from stage import Stage

# Name, size, frames per second.
VIDEOS = (("1080p60", 1920, 1080, 60), ("4k30", 3840, 2160, 30))
# The first that there is of each kind.
ENCODERS = {
    "h264": (("x264enc speed-preset=veryfast bitrate=12000 key-int-max=60", "h264parse"),
             ("vah264enc bitrate=12000", "h264parse"), ("nvh264enc bitrate=12000", "h264parse")),
    "h265": (("x265enc speed-preset=ultrafast bitrate=8000 key-int-max=60", "h265parse"),
             ("vah265enc bitrate=8000", "h265parse"), ("nvh265enc bitrate=8000", "h265parse")),
    "vp9": (("vp9enc deadline=1 cpu-used=8 threads=4 row-mt=true target-bitrate=8000000 keyframe-max-dist=60", None),),
    "av1": (("svtav1enc preset=12 target-bitrate=6000", "av1parse"), ("vaav1enc", "av1parse")),
}

QML = (Path(__file__).parent / "play.qml").read_text()


def make(folder):
    folder.mkdir(parents=True, exist_ok=True)
    for kind, encoders in ENCODERS.items():
        there = lambda e: subprocess.run(["gst-inspect-1.0", e[0].split()[0]], capture_output=True).returncode == 0
        encoder = next(filter(there, encoders), None)
        if not encoder:
            print(f"no encoder for {kind}")
            continue
        for name, w, h, rate in VIDEOS:
            file = folder / f"{kind}-{name}.mkv"
            pipeline = [f"videotestsrc num-buffers={rate * 8} pattern=ball motion=sweep",
                        f"video/x-raw,format=I420,width={w},height={h},framerate={rate}/1", "videoconvert", *encoder,
                        "matroskamux", f"filesink location={file}"]
            done = subprocess.run(["gst-launch-1.0", "-q", *" ! ".join(filter(None, pipeline)).split()],
                                  capture_output=True, text=True)
            print(file if done.returncode == 0 else f"{file}: {done.stderr[-300:]}", flush=True)
            if done.returncode:
                file.unlink(missing_ok=True)


def used(pid):
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def private_mb(pid):
    text = Path(f"/proc/{pid}/smaps_rollup").read_text()
    return sum(int(n) for n in re.findall(r"Private_\w+: +(\d+)", text)) / 1024


def play(stage, command, video, seconds, count):
    """Processor and frames per second, memory, and what the program said."""
    file = stage.dir / "play.qml"
    file.write_text(QML.replace("Qt.application.arguments[Qt.application.arguments.length - 1]", f'"{video.as_uri()}"'))
    words = shlex.split(command)
    env = dict(w.split("=", 1) for w in words if re.match(r"[A-Z_0-9]+=", w))
    gst = stage.dir / "gst.log"
    if count:
        env |= {"WAYLAND_DEBUG": "client", "GST_DEBUG": "GST_ELEMENT_FACTORY:4,appsink:5", "GST_DEBUG_FILE": str(gst),
                "GST_DEBUG_NO_COLOR": "1", "QT_LOGGING_RULES": "qt.multimedia.*=true"}
        gst.unlink(missing_ok=True)
    process = stage.spawn("player", [w for w in words if not re.match(r"[A-Z_0-9]+=", w)] + [file], env)
    log = stage.log
    log.write_text("")

    def goes_on():
        if process.poll() is not None:
            raise RuntimeError(f"it ended with {process.returncode}: {log.read_text(errors='replace')[-2000:]}")

    time.sleep(4)
    goes_on()
    begin, before, from_byte = time.monotonic(), used(process.pid), log.stat().st_size
    time.sleep(seconds)
    goes_on()
    spent, took = used(process.pid) - before, time.monotonic() - begin
    data = log.read_bytes()
    shown = len(re.findall(rb"wl_surface[@#]\d+\.commit", data[from_byte:]))
    said = data.decode(errors="replace")
    memory = private_mb(process.pid)
    stage.end("player")
    if failed := re.search(".*FAILED.*", said):
        raise RuntimeError(failed[0])
    if count and gst.exists():
        said += "\n" + how(gst.read_text(errors="replace"))
    return spent / took, shown / took, memory, said


def how(log):
    """The decoder and the picture it gives, from GStreamer's log."""
    decoders = re.findall(r'creating element "(\w*dec)"', log)
    formats = re.findall(r"activating pad caps (video/x-raw[^,]*).*?(?:drm-format|format)=\(string\)([^,;]+)", log)
    formats = [m for m in formats if m[1] != "DMA_DRM"] or re.findall(r"activating pad caps (.{120})", log)
    formats = dict.fromkeys(" ".join(m) if isinstance(m, tuple) else m for m in formats)
    return f"HOW {', '.join(dict.fromkeys(decoders)) or 'no decoder'}; {' then '.join(formats)}"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("videos", nargs="*", type=lambda p: Path(p).resolve(strict=True))
    parser.add_argument("--make", type=Path, metavar="FOLDER", help="only make videos to play there")
    parser.add_argument("--program", action="append", default=[], metavar="NAME=COMMAND")
    parser.add_argument("--sway", default=shutil.which("sway"))
    parser.add_argument("--gpu", action="store_true", help="draw with the machine's driver, not in software")
    parser.add_argument("--seconds", type=float, default=10)
    parser.add_argument("--times", type=int, default=3)
    options = parser.parse_args()
    if options.make:
        return make(options.make)
    if not (options.videos and options.program and options.sway):
        parser.error("name a video, a --program, and with --sway a sway if there is none in PATH")
    stage = Stage(SimpleNamespace(sway=options.sway, gpu=options.gpu, backend=None, keep=False, app=None, env=[],
                                  renderer="gles2" if options.gpu else "pixman"))
    try:
        stage.swaymsg("output * resolution 1920x1080@60Hz")
        print("| video | program | processor | frames/s | private MB |\n| --- | --- | --- | --- | --- |")
        notes = []
        for video in options.videos:
            for name, command in (p.split("=", 1) for p in options.program):
                try:
                    runs = [play(stage, command, video, options.seconds, False) for _ in range(options.times)]
                    _, shown, _, told = play(stage, command, video, 5, True)
                except RuntimeError as e:
                    stage.end("player")
                    print(f"| {video.name} | {name} | {str(e)[-300:]!r} | | |", flush=True)
                    continue
                spent = sorted(r[0] for r in runs)
                memory = sorted(r[2] for r in runs)[len(runs) // 2]
                print(f"| {video.name} | {name} | {spent[len(spent) // 2]:.0%} ({spent[0]:.0%} to {spent[-1]:.0%}) "
                      f"| {shown:.0f} | {memory:.0f} |", flush=True)
                said = [*told.splitlines(), *(line for r in runs for line in r[3].splitlines())]
                told = ("HOW ", "goes through the processor", "hw accel", "HWAccel", "hw decoder")
                notes += [f"{video.name}, {name}: {line.strip()}" for line in dict.fromkeys(said)
                          if any(t in line for t in told) and "encoder" not in line][:12]
        print("", *notes, sep="\n")
    finally:
        stage.close()


if __name__ == "__main__":
    main()
