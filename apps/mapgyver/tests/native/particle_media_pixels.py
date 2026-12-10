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
    rgba = image.tobytes()
    pixels = zip(rgba[0::4], rgba[1::4], rgba[2::4], rgba[3::4])
    mask = bytearray()
    groups = {"red": [0, 0, 0, image.height, -1, 0], "green": [0, 0, 0, image.height, -1, 0]}
    for index, (r, g, b, a) in enumerate(pixels):
        mask.append(b > r + 15 and g > r + 10 and a > 10)
        if a <= 24:
            continue
        group = "red" if r > max(g, b) + 32 else ("green" if g > max(r, b) + 32 else None)
        if group:
            sample = groups[group]
            sample[0] += 1
            x = index % image.width
            sample[1] += x
            y = index // image.width
            sample[2] += y
            sample[3] = min(sample[3], y)
            sample[4] = max(sample[4], y)
            sample[5] += abs(x - image.width / 2) < image.width * .05 and abs(y - image.height / 2) < image.height * .05
    return {
        "particles": sum(mask),
        "transparent": image.getchannel("A").histogram()[0],
        "hash": hashlib.sha256(mask).hexdigest(),
        "rgbaHash": hashlib.sha256(rgba).hexdigest(),
        **{name: {"count": count, "x": x / count if count else None, "y": y / count if count else None,
                  "height": bottom - top + 1 if count else 0, "center": center}
           for name, (count, x, y, top, bottom, center) in groups.items()},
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
