"""Extract searchable metadata from the pinned ShaderToy archive. No shader code is emitted."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import unicodedata
from zipfile import ZipFile


REVISION = "f6d538adf936215ccf2d11ba9b4a6c79ccb448c5"
ARCHIVE_SHA256 = "ccf7d6454cefdfc5fc242256e58812e13470cafce5638b5b87b1ec8a74eb47eb"
ROOT = Path(__file__).resolve().parents[3]
EXTERNAL_INPUTS = {"texture", "video", "webcam"}


def describe(data, shader_id):
    shader = data["Shader"]
    info = shader["info"]
    if info["id"] != shader_id:
        return None
    title = info["name"]
    if not isinstance(title, str):
        return None
    title = " ".join(title.split())
    if not title or len(title.encode("utf-8")) > 240 or any(unicodedata.category(char) == "Cc" for char in title):
        return None
    passes = shader["renderpass"]
    pass_types = [stage["type"] for stage in passes]
    if len(passes) > 6 or pass_types.count("image") != 1 or any(
        kind not in {"image", "buffer", "common"} for kind in pass_types
    ):
        return None
    inputs = [value for stage in passes if stage["type"] != "common" for value in stage.get("inputs", [])]
    kinds = [value.get("ctype", value.get("type")) for value in inputs]
    if any(kind != "buffer" and kind not in EXTERNAL_INPUTS for kind in kinds):
        return None
    likes = info.get("likes", 0)
    if not isinstance(likes, int):
        likes = 0
    return (-likes, title.casefold(), shader_id, title, any(kind in EXTERNAL_INPUTS for kind in kinds))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    with args.archive.open("rb") as file:
        if hashlib.file_digest(file, "sha256").hexdigest() != ARCHIVE_SHA256:
            parser.error("Use the GitHub ZIP for the pinned archive revision")

    entries = []
    with ZipFile(args.archive) as archive:
        for member in archive.infolist():
            path = re.fullmatch(r"shadertoy-api-shaders-" + REVISION + r"/shaders/([a-zA-Z0-9]{6})\.json", member.filename)
            if not path or member.file_size > 127 * 1024:
                continue
            try:
                row = describe(json.loads(archive.read(member)), path[1])
            except (KeyError, TypeError, UnicodeError, json.JSONDecodeError):
                continue
            if row:
                entries.append(row)

    index = f"# {REVISION}\n" + "".join(
        f"{shader_id}\t{int(texture)}\t{title}\n" for _, _, shader_id, title, texture in sorted(entries)
    )
    target = ROOT / "catalog" / "shadertoy-index.tsv"
    if args.check:
        if target.read_text(encoding="utf-8") != index:
            parser.error("The ShaderToy index differs from the pinned archive")
    else:
        target.write_text(index, encoding="utf-8", newline="\n")
    print(f"{len(entries)} entries")


if __name__ == "__main__":
    main()
