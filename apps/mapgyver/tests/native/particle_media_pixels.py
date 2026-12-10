"""Read the motion and alpha of particle pixels from owned preview and Screen captures."""
import ctypes
from ctypes import wintypes
import hashlib
import json
from pathlib import Path
import sys
import time

from PIL import Image

from window_capture import client_geometry, visible_owned_window


def metrics(image):
    image = image.convert("RGBA")
    # Default particles are cyan, including partially covered and composited pixels.
    mask = bytes(b > r + 15 and g > r + 10 and a > 10 for r, g, b, a in image.getdata())
    return {
        "particles": sum(mask),
        "transparent": image.getchannel("A").histogram()[0],
        "hash": hashlib.sha256(mask).hexdigest(),
        "rgbaHash": hashlib.sha256(image.tobytes()).hexdigest(),
    }


def preview(ready):
    user = ctypes.windll.user32
    user.GetForegroundWindow.restype = wintypes.HWND
    hwnd = user.GetForegroundWindow()
    box, dpr = ready["box"], ready["dpr"]
    captures = []
    for _ in range(3):
        image, bounds = visible_owned_window(hwnd, ready["pid"])
        client = client_geometry(hwnd)["client_desktop_origin"]
        x = client[0] - bounds[0] + box["x"] * dpr
        y = client[1] - bounds[1] + box["y"] * dpr
        width, height = box["width"] * dpr, box["height"] * dpr
        # Don't mistake other UI chrome and colored badges for particles.
        crop = image.crop((round(x + width * .15), round(y + height * .15),
                           round(x + width * .85), round(y + height * .85)))
        crop.save(Path(sys.argv[2]).parent / f"preview-{len(captures)}.png")
        captures.append(metrics(crop))
        time.sleep(.15)
    return captures


if __name__ == "__main__":
    mode, location = sys.argv[1:]
    if mode == "screen":
        result = metrics(Image.open(location))
    else:
        assert mode == "preview"
        result = preview(json.loads(Path(location).read_text()))
    print(json.dumps(result))
