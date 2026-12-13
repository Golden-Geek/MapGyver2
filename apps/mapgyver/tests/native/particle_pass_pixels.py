"""Independent Screen observations for the native particle timing fixture."""
import hashlib
import json
from pathlib import Path
import sys

from PIL import Image, ImageChops


def load(label):
    with Image.open(root / label / "pixels.png") as screen:
        assert screen.size == (1920, 1080)
        return screen.convert("RGB")


def cyan(image):
    red, green, blue = image.split()
    return sum(ImageChops.darker(ImageChops.subtract(green, red),
                                ImageChops.subtract(blue, red)).histogram()[16:])


def strongest(image):
    red, green, blue = image.split()
    return ImageChops.lighter(red, ImageChops.lighter(green, blue))


def changed(first, second):
    return sum(strongest(ImageChops.difference(first, second)).histogram()[1:])


def shaft(dry, lit):
    """Take brightening only outside the emissive coverage of the held particles."""
    air = strongest(load("coverage")).point([255] + [0] * 255)
    added = strongest(ImageChops.subtract(load(lit), load(dry)))
    visible = added.point([0] * 7 + [255] * 249)
    mask = ImageChops.multiply(air, visible)
    return mask, air.histogram()[255]


def concert_images(paused):
    initial, air = shaft("dry", "wet")
    shifted, shifted_air = shaft("shifted-dry", "shifted-wet")
    return {
        "darkLiveMax": strongest(load("live-blackout")).getextrema()[1],
        "darkPausedMax": strongest(load("paused-blackout")).getextrema()[1],
        "recoveredLivePixels": sum(strongest(load("live-recovered")).histogram()[13:]),
        "hazeRestoredPixels": changed(paused, load("wet")),
        "shiftedHazeRestoredPixels": changed(load("shifted"), load("shifted-wet")),
        "rigRestoredPixels": changed(load("shifted-wet"), load("paused-recovered")),
        "airPixels": [air, shifted_air],
        "firstShaftPixels": initial.histogram()[255],
        "shiftedShaftPixels": shifted.histogram()[255],
        "shiftedShaftMaskPixels": ImageChops.difference(initial, shifted).histogram()[255],
    }


if __name__ == "__main__":
    root = Path(sys.argv[1])
    case = json.loads((root / "case.json").read_text())
    before, after = load("before"), load("after")
    result = {
        "cyanPixels": [cyan(before), cyan(after)],
        "motionPixels": sum(strongest(ImageChops.difference(before, after)).histogram()[3:]),
        "rgbSha256": [hashlib.sha256(image.tobytes()).hexdigest() for image in (before, after)],
    }
    controls = sorted(root.glob("control-*"))
    if controls:
        result["controls"] = {
            entry.name.removeprefix("control-"): cyan(load(entry.name)) for entry in controls
        }
    if case.get("solid"):
        paused = load("paused")
        brighter = ImageChops.subtract(load("unshadowed"), paused)
        restored = strongest(ImageChops.difference(load("restored"), paused))
        held = strongest(ImageChops.difference(load("held"), paused))
        result["brighterWithoutShadows"] = sum(strongest(brighter).histogram()[4:])
        result["heldChangedPixels"] = sum(held.histogram()[1:])
        result["heldMaxError"] = held.getextrema()[1]
        result["restoredChangedPixels"] = sum(restored.histogram()[1:])
        result["restoredMaxError"] = restored.getextrema()[1]
        if (root / "repeat-0").is_dir():
            result["cycles"] = []
            previous = load("restored")
            unshadowed = load("unshadowed")
            for cycle in range(4):
                held_again = load(f"repeat-{cycle}")
                off = load(f"off-{cycle}")
                on = load(f"on-{cycle}")
                result["cycles"].append({
                    "held": changed(previous, held_again),
                    "unshadowed": changed(off, unshadowed),
                    "restored": changed(on, paused),
                    "sinceLastRestore": changed(on, previous),
                })
                previous = on
        if case.get("concert"):
            result["concert"] = concert_images(paused)
    print(json.dumps(result))
