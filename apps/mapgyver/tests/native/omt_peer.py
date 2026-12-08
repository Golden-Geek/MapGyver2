"""Independent OMT SDK peers for the native MapGyver round-trip test."""
import argparse
import ctypes as c
import json
from pathlib import Path
import time

VIDEO = 2
BGRA = int.from_bytes(b"BGRA", "little")


class Frame(c.Structure):
    _fields_ = [
        ("type", c.c_int32), ("timestamp", c.c_int64), ("codec", c.c_int32),
        ("width", c.c_int32), ("height", c.c_int32), ("stride", c.c_int32),
        ("flags", c.c_int32), ("rate_n", c.c_int32), ("rate_d", c.c_int32),
        ("aspect", c.c_float), ("color_space", c.c_int32), ("sample_rate", c.c_int32),
        ("channels", c.c_int32), ("samples_per_channel", c.c_int32),
        ("data", c.c_void_p), ("data_length", c.c_int32),
        ("compressed", c.c_void_p), ("compressed_length", c.c_int32),
        ("metadata", c.c_void_p), ("metadata_length", c.c_int32),
    ]


def api(path):
    c.CDLL(str(path / "libvmx.dll"))
    omt = c.CDLL(str(path / "libomt.dll"))
    for name, result, args in (
        ("omt_send_create", c.c_void_p, [c.c_char_p, c.c_int]),
        ("omt_send_getaddress", c.c_int, [c.c_void_p, c.c_char_p, c.c_int]),
        ("omt_send", c.c_int, [c.c_void_p, c.POINTER(Frame)]),
        ("omt_send_destroy", None, [c.c_void_p]),
        ("omt_receive_create", c.c_void_p, [c.c_char_p, c.c_int, c.c_int, c.c_int]),
        ("omt_receive", c.POINTER(Frame), [c.c_void_p, c.c_int, c.c_int]),
        ("omt_receive_destroy", None, [c.c_void_p]),
        ("omt_discovery_getaddresses", c.POINTER(c.c_char_p), [c.POINTER(c.c_int)]),
    ):
        fn = getattr(omt, name)
        fn.restype = result
        fn.argtypes = args
    return omt


def send(omt, args):
    sender = omt.omt_send_create(args.name.encode(), 0)
    assert sender
    address = c.create_string_buffer(1024)
    try:
        assert omt.omt_send_getaddress(sender, address, len(address)) > 0
        print(json.dumps({"address": address.value.decode()}), flush=True)
        width, height = 96, 64
        pixel = b"\x18\x29\xe7\xff"
        pixels = c.create_string_buffer(pixel * (width * height))
        frame = Frame(type=VIDEO, codec=BGRA, width=width, height=height,
                      stride=4 * width, rate_n=30, rate_d=1,
                      aspect=width / height, data=c.addressof(pixels),
                      data_length=width * height * 4)
        start = time.monotonic_ns()
        while time.monotonic_ns() - start < 120_000_000_000:
            frame.timestamp = (time.monotonic_ns() - start) // 100
            omt.omt_send(sender, c.byref(frame))
            time.sleep(1 / 30)
    finally:
        omt.omt_send_destroy(sender)


def receive(omt, args):
    until = time.monotonic() + 16
    suffix = f" ({args.name})"
    source = None
    while time.monotonic() < until and source is None:
        count = c.c_int()
        names = omt.omt_discovery_getaddresses(c.byref(count))
        for index in range(count.value):
            if names[index].decode().endswith(suffix):
                source = names[index].decode()
                break
        if source is None:
            time.sleep(0.1)
    assert source, f"Could not discover {args.name}"
    receiver = omt.omt_receive_create(source.encode(), VIDEO, 2, 0)
    assert receiver
    samples = []
    try:
        while time.monotonic() < until:
            frame_ptr = omt.omt_receive(receiver, VIDEO, 150)
            if not frame_ptr:
                continue
            frame = frame_ptr.contents
            if (frame.width, frame.height) != (128, 72):
                continue
            offset = frame.stride * (frame.height // 2) + 4 * (frame.width // 2)
            b, g, r, _ = c.string_at(frame.data + offset, 4)
            samples.append([r, g, b])
            if abs(r - 231) <= 24 and abs(g - 41) <= 24 and abs(b - 24) <= 24:
                print(json.dumps({
                    "address": source, "width": frame.width, "height": frame.height,
                    "rate": [frame.rate_n, frame.rate_d], "rgb": [r, g, b],
                }), flush=True)
                return
        raise AssertionError(f"Expected composed colour via OMT. Last samples: {samples[-5:]}")
    finally:
        omt.omt_receive_destroy(receiver)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("role", choices=["send", "receive"])
    parser.add_argument("runtime", type=Path)
    parser.add_argument("name")
    options = parser.parse_args()
    (send if options.role == "send" else receive)(api(options.runtime), options)
