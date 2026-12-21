#!/usr/bin/env python3
"""Compare demo binaries inside scripts/with-build on an unlocked Mac."""
import argparse
import ctypes
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


# Darwin's rusage_info_v2 starts with a 16-byte UUID, followed by 18 uint64s.
LIBPROC = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
LIBPROC.proc_pid_rusage.argtypes = (ctypes.c_int, ctypes.c_int, ctypes.c_void_p)
PAGES = ("chat", "label-chips", "labels-dialog", "photos", "sticker-animated")


def footprint(pid):
    usage = (ctypes.c_uint64 * 20)()
    if LIBPROC.proc_pid_rusage(pid, 2, ctypes.byref(usage)):
        raise OSError(ctypes.get_errno(), "proc_pid_rusage")
    return usage[9] / (1024 * 1024)  # ri_phys_footprint, MiB


def visible(pid, activate=False):
    # Only target this invocation's child. Never send commands to the installed app.
    script = [f'tell application "System Events" to tell (first process whose unix id is {pid})']
    if activate:
        script.extend([
            "set frontmost to true",
            'if (count of windows) is 0 then click menu item "Show FS Whats" of menu 1 of menu bar item "Window" of menu bar 1',
        ])
    script.extend(["return frontmost and ((count of windows) > 0)", "end tell"])
    result = subprocess.run(
        ["osascript", "-"], input="\n".join(script), text=True, capture_output=True, timeout=5
    )
    return result.returncode == 0 and result.stdout.strip() == "true"


def measure(binary, page, work):
    with tempfile.TemporaryDirectory(dir=work) as home:
        env = dict(os.environ, HOME=home, CFFIXED_USER_HOME=home, FS_WHATS_SWIFT_LABELS="1")
        with subprocess.Popen(
            [binary, "--demo", "--demo-page", page, "--demo-size", "1096x781"],
            env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        ) as child:
            try:
                samples = []
                checks = []
                for tick in range(104):
                    if child.poll() is not None:
                        raise RuntimeError(f"{page} exited before measurement")
                    samples.append(footprint(child.pid))
                    if tick == 36:
                        visible(child.pid, activate=True)
                    if tick in (79, 91, 103):
                        checks.append(visible(child.pid))
                    time.sleep(0.25)
                return statistics.median(samples[-24:]), max(samples), all(checks)
            finally:
                child.terminate()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", nargs="+", type=Path)
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--page", choices=(*PAGES, "label-menu", "history-spike", "history-rich", "history-date", "history-media", "history-replies", "history-motion", "history-clips", "poll-voted", "interactive-actions", "interactive-media", "carousel", "carousel-pair", "live,shared-contact", "preview", "video-expanded", "motion-viewer"), action="append")
    args = parser.parse_args()
    if "FS_WHATS_WORK" not in os.environ:
        parser.error("run inside scripts/with-build")
    if args.rounds < 1 or not all(p.is_file() for p in args.binaries):
        parser.error("provide demo executables and a positive number of rounds")
    print("round binary page median_MiB sampled_peak_MiB foreground", flush=True)
    for run in range(args.rounds):
        order = args.binaries[::-1] if run % 2 else args.binaries
        for page in args.page or PAGES:
            for binary in order:
                median, peak, front = measure(binary.resolve(), page, os.environ["FS_WHATS_WORK"])
                print(run + 1, binary.name, page, f"{median:.2f}", f"{peak:.2f}", front, flush=True)


if __name__ == "__main__":
    main()
