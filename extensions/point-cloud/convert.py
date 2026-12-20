"""Convert into a new sibling directory, preserving originals and existing conversions."""

import hashlib
import os
import subprocess
import tempfile
import zipfile
from pathlib import Path

import numpy as np
import requests

VERSION = "2.1.5"
NAME = f"PotreeConverter_{VERSION}_x64_windows"
URL = (
    f"https://github.com/potree/PotreeConverter/releases/download/{VERSION}/{NAME}.zip"
)
DIGEST = "a05bc3a936e41705649dc41b9ae4300ee5273ed23a3f1845e94690ca142e6248"


def converter():
    base = Path(os.environ["LOCALAPPDATA"]) / "MapGyverPointCloud"
    exe = base / NAME / "PotreeConverter.exe"
    if not exe.exists():
        base.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=base) as tmp:
            archive = Path(tmp) / "converter.zip"
            response = requests.get(URL, timeout=90)
            response.raise_for_status()
            if hashlib.sha256(response.content).hexdigest() != DIGEST:
                raise ValueError("PotreeConverter checksum mismatch")
            archive.write_bytes(response.content)
            with zipfile.ZipFile(archive) as z:
                for file in z.namelist():
                    if file in (
                        NAME + "/PotreeConverter.exe",
                        NAME + "/laszip.dll",
                    ) or file.startswith(NAME + "/licenses/"):
                        z.extract(file, tmp)
            (Path(tmp) / NAME).rename(base / NAME)
    return exe


def batches(path):
    suffix = path.suffix.lower()
    if suffix == ".pcd":
        from pypcd4 import PointCloud

        cloud = PointCloud.from_path(path)
        color = next((k for k in ("rgb", "rgba") if k in cloud.fields), None)
        yield (
            cloud.numpy(["x", "y", "z"]),
            cloud.decode_rgb(cloud.numpy([color]).ravel()) if color else None,
        )
    elif suffix == ".ply":
        from plyfile import PlyData

        v = PlyData.read(str(path))["vertex"].data
        for start in range(0, len(v), 500000):
            part = v[start : start + 500000]
            rgb = (
                np.column_stack([part[k] for k in ("red", "green", "blue")])
                if "red" in v.dtype.names
                else None
            )
            if rgb is not None and rgb.dtype.kind == "f" and rgb.max() <= 1:
                rgb = rgb * 255
            yield np.column_stack([part[k] for k in "xyz"]), rgb
    elif suffix == ".e57":
        import pye57

        with pye57.E57(str(path)) as e:
            for i in range(e.scan_count):
                data = e.read_scan(i, colors=True, ignore_missing_fields=True)
                yield (
                    np.column_stack([data["cartesian" + k] for k in "XYZ"]),
                    np.column_stack(
                        [data["color" + k] for k in ("Red", "Green", "Blue")]
                    )
                    if "colorRed" in data
                    else None,
                )
    elif suffix in (".xyz", ".xyzrgb", ".txt", ".csv", ".pts"):
        with path.open(encoding="utf-8-sig") as file:
            if suffix == ".pts":
                int(file.readline())
            while True:
                lines = file.readlines(8000000)
                if not lines:
                    break
                values = np.loadtxt(
                    lines, delimiter="," if suffix == ".csv" else None, ndmin=2
                )
                if values.shape[1] not in (3, 4, 6, 7):
                    raise ValueError("Expected XYZ, optional intensity, optional RGB")
                yield values[:, :3], values[:, -3:] if values.shape[1] >= 6 else None
    else:
        raise ValueError("Choose LAS, LAZ, E57, PCD, PLY, XYZ, XYZRGB, PTS, TXT or CSV")


def to_las(path, target):
    from contextlib import ExitStack

    import laspy

    with ExitStack() as stack:
        writer = None
        for xyz, rgb in batches(path):
            valid = np.isfinite(xyz).all(axis=1)
            xyz = xyz[valid]
            if not len(xyz):
                continue
            if writer is None:
                header = laspy.LasHeader(point_format=2, version="1.2")
                header.offsets = xyz[0].copy()
                header.scales = np.full(3, 0.001)
                writer = stack.enter_context(
                    laspy.open(target, mode="w", header=header)
                )
            pts = laspy.ScaleAwarePointRecord.zeros(len(xyz), header=header)
            pts.x, pts.y, pts.z = xyz.T
            if rgb is None:
                pts.red[:] = pts.green[:] = pts.blue[:] = 65535
            else:
                rgb = rgb[valid].astype(float)
                factor = 256 if rgb.max() <= 255 else 1
                pts.red, pts.green, pts.blue = (
                    np.clip(rgb * factor, 0, 65535).astype("u2").T
                )
            writer.write_points(pts)
        if writer is None:
            raise ValueError("No valid points")


def convert(source):
    source = Path(source).resolve(strict=True)
    if source.is_dir() and (source / "metadata.json").is_file():
        return source / "metadata.json"
    if source.name == "metadata.json":
        return source
    dest = source.with_name(source.stem + "-potree")
    if dest.exists():
        raise FileExistsError(
            f"{dest} already exists. Open its metadata.json or choose another name."
        )
    if source.suffix.lower() == ".zip":
        return unpack(source, dest)
    exe = converter()
    with tempfile.TemporaryDirectory(dir=source.parent) as tmp:
        tmp = Path(tmp)
        if source.is_file() and source.suffix.lower() not in (".las", ".laz"):
            to_las(source, tmp / "input.las")
            source = tmp / "input.las"
        output = tmp / "result"
        log = tmp / "converter.log"
        with log.open("wb") as f:
            result = subprocess.run(
                [exe, source, "-o", output, "--encoding", "DEFAULT"],
                check=False,
                cwd=tmp,
                stdout=f,
                stderr=subprocess.STDOUT,
                creationflags=subprocess.CREATE_NO_WINDOW,
            )
        if result.returncode or not all(
            (output / name).is_file()
            for name in ("metadata.json", "hierarchy.bin", "octree.bin")
        ):
            raise ValueError(
                "Conversion failed. " + log.read_text(errors="replace")[-600:]
            )
        output.rename(dest)
    return dest / "metadata.json"


def unpack(source, dest):
    """Extract only the three Potree files into a fresh sibling directory."""
    import shutil

    with (
        zipfile.ZipFile(source) as archive,
        tempfile.TemporaryDirectory(dir=dest.parent) as tmp,
    ):
        names = set(archive.namelist())
        roots = [
            n[: -len("metadata.json")]
            for n in names
            if n.split("/")[-1] == "metadata.json"
            and n[: -len("metadata.json")] + "octree.bin" in names
        ]
        if len(roots) != 1:
            raise ValueError("Expected exactly one Potree 2 cloud in this ZIP")
        files = ["metadata.json", "hierarchy.bin", "octree.bin"]
        entries = [archive.getinfo(roots[0] + name) for name in files]
        total = sum(entry.file_size for entry in entries)
        if total > shutil.disk_usage(tmp).free - 1024**3:
            raise ValueError(f"Insufficient space to extract {total:,} bytes")
        output = Path(tmp) / "result"
        output.mkdir()
        for name, entry in zip(files, entries):
            with archive.open(entry) as src, (output / name).open("xb") as out:
                shutil.copyfileobj(src, out, length=4 * 1024**2)
        output.rename(dest)
    return dest / "metadata.json"

if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description="Create a portable Potree 2 directory")
    parser.add_argument("source", type=Path)
    print(convert(parser.parse_args().source))
