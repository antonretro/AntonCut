"""Screen check: take windowless pictures of AntonCut's main screens and
compare them with the last good ones, so a change that breaks how a screen
looks is caught right after the build, not by Anthony.

    python tools/screen_check.py              # check (after every build)
    python tools/screen_check.py --update     # the new pictures become the good ones
    python tools/screen_check.py --exe path/to/AntonCut.exe

Pictures use only the test media in `testmedia/`, never a real project, and
the windowless mode touches no settings or project files. The good pictures
live in `tests/screens/`; each run writes to `tests/screens/last-run/`, with a
`<name>-diff.png` (changed pixels in red) for every screen that changed.

The version/time corner of the bottom bar and the toast corner are left out
of the comparison: they change on every build.
"""
import argparse
import os
import shutil
import subprocess
import sys

import numpy as np
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
GOOD = os.path.join(ROOT, "tests", "screens")
RUN = os.path.join(GOOD, "last-run")
MEDIA = os.path.join(ROOT, "testmedia")
DEFAULT_EXE = r"C:/Users/Anthony/rc-build/quick/AntonCut.exe"
SIZE = (1280, 800)

FOOTAGE = [os.path.join(MEDIA, "top-screen.mp4"), os.path.join(MEDIA, "voiceover.wav")]

# name, arguments after `--picture out.png --size WxH`
SCREENS = [
    ("home", ["--home", "--wait", "2"]),
    ("edit", FOOTAGE + ["--timeline", "--wait", "4"]),
    ("edit-selected", FOOTAGE + ["--timeline", "--select-first", "--inspect", "--wait", "4"]),
    ("focus", FOOTAGE + ["--timeline", "--focus-first", "--wait", "4"]),
    ("look", FOOTAGE + ["--timeline", "--select-first", "--look", "--wait", "4"]),
    ("sound", FOOTAGE + ["--timeline", "--sound", "--wait", "4"]),
    ("captions", FOOTAGE + ["--timeline", "--captions", "--wait", "3"]),
    ("ship", FOOTAGE + ["--timeline", "--ship", "--wait", "3"]),
    ("commands", FOOTAGE + ["--timeline", "--commands", "--wait", "5"]),
]

# A pixel counts as changed past this much (0-255, any channel), and a
# screen as changed when more pixels than this did (a new small button is
# a few hundred).
PIXEL = 40
MAX_PIXELS = 120


# Parts of one screen that change by themselves (boxes in 1280x800 pixels).
MASKS = {
    "ship": [(520, 560, 760, 592)],  # "Space: needs about .. GB, .. GB free."
}


def ignored(h, w, name=""):
    """Mask of the corners that change on every build."""
    m = np.zeros((h, w), bool)
    for x0, y0, x1, y1 in MASKS.get(name, []):
        k = w / 1280
        m[int(y0 * k):int(y1 * k), int(x0 * k):int(x1 * k)] = True
    sx, sy = w / 1600, h / 1000
    m[int(950 * sy):, int(1200 * sx):] = True  # version, build time, opened-in-ms
    m[int(760 * sy):int(950 * sy), int(1150 * sx):] = True  # toasts
    m[:int(30 * sy), int(600 * sx):int(1000 * sx)] = True  # title "Saved" / time
    return m


def take(exe, name, args):
    out = os.path.join(RUN, name + ".png")
    if os.path.exists(out):
        os.remove(out)
    cmd = [exe, "--picture", out, "--size", f"{SIZE[0]}x{SIZE[1]}"] + args
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=180)
    if not os.path.exists(out):
        return None, (r.stderr or r.stdout or f"exit {r.returncode}").strip()[-400:]
    return out, None


def compare(good, new, diff_out, name=""):
    a = np.asarray(Image.open(good).convert("RGB")).astype(np.int16)
    b = np.asarray(Image.open(new).convert("RGB")).astype(np.int16)
    if a.shape != b.shape:
        return a.shape[0] * a.shape[1], None
    changed = (np.abs(a - b).max(axis=2) > PIXEL) & ~ignored(*a.shape[:2], name)
    count = int(changed.sum())
    box = None
    if count > MAX_PIXELS:
        dim = (b * 0.35).astype(np.uint8)
        dim[changed] = (255, 40, 40)
        Image.fromarray(dim).save(diff_out)
        ys, xs = np.nonzero(changed)
        box = (int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max()))
    return count, box


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--update", action="store_true", help="keep the new pictures as the good ones")
    ap.add_argument("--exe", default=DEFAULT_EXE)
    ap.add_argument("--only", nargs="*", help="just these screens")
    o = ap.parse_args()
    if not os.path.isfile(o.exe):
        sys.exit(f"No AntonCut at {o.exe}: build it first.")
    os.makedirs(RUN, exist_ok=True)
    for f in os.listdir(RUN):
        if f.endswith("-diff.png"):
            os.remove(os.path.join(RUN, f))
    failed = []
    for name, args in SCREENS:
        if o.only and name not in o.only:
            continue
        new, err = take(o.exe, name, args)
        if new is None:
            print(f"  FAIL  {name}: no picture ({err})")
            failed.append(name)
            continue
        good = os.path.join(GOOD, name + ".png")
        if o.update or not os.path.exists(good):
            shutil.copyfile(new, good)
            print(f"  kept  {name}")
            continue
        count, box = compare(good, new, os.path.join(RUN, name + "-diff.png"), name)
        if count > MAX_PIXELS:
            print(f"  DIFF  {name}: {count} pixels changed, within {box} (see last-run/{name}-diff.png)")
            failed.append(name)
        else:
            print(f"  ok    {name}")
    if failed:
        print(f"\n{len(failed)} screen(s) changed: {', '.join(failed)}. If the change was meant, run with --update.")
        sys.exit(1)
    print("\nAll screens as before.")


if __name__ == "__main__":
    main()
