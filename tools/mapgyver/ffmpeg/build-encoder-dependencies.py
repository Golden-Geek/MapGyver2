"""Build the pinned static codecs used by the shared FFmpeg SDK."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
from tempfile import NamedTemporaryFile, TemporaryDirectory


def run(*arguments, **kwargs):
    subprocess.run(arguments, check=True, **kwargs)


def extract(name, pin, downloads, work):
    archive = downloads / f"{name}-source.tar.gz"

    def matches(path):
        return (path.is_file() and path.stat().st_size == pin["bytes"]
                and hashlib.sha256(path.read_bytes()).hexdigest() == pin["sha256"])

    if not matches(archive):
        with NamedTemporaryFile(dir=downloads, delete=False) as temporary:
            path = Path(temporary.name)
        try:
            run("curl", "--fail", "--location", "--retry", "3", "--max-time", "120",
                "--output", str(path), pin["url"])
            if not matches(path):
                raise ValueError(f"{name} source archive does not match its pin")
            path.replace(archive)
        finally:
            path.unlink(missing_ok=True)

    source = work / pin["root"]
    if not source.exists():
        with TemporaryDirectory(dir=work) as temporary:
            with tarfile.open(archive, "r:gz") as stream:
                stream.extractall(temporary, filter="data")
            (Path(temporary) / pin["root"]).rename(source)
    return source


def build(args):
    prefix = args.work / "install"
    prefix.mkdir(parents=True, exist_ok=True)
    args.downloads.mkdir(parents=True, exist_ok=True)
    pins = json.loads(args.pin.read_text())["encoder_dependencies"]
    sources = {name: extract(name, pin, args.downloads, args.work) for name, pin in pins.items()}
    notices = prefix / "notices"
    notices.mkdir(exist_ok=True)
    for name, source in sources.items():
        shutil.copyfile(source / "COPYING", notices / f"{name}-COPYING.txt")

    # Keep builds in the archive tree so its generated files and pkg-config data share one prefix.
    x264 = sources["x264"]
    shell = "sh" if args.platform == "windows-x64" else "bash"
    cmake_generator = []
    x264_platform = []
    cxx_runtime = "-lc++"
    if args.platform == "windows-x64":
        cmake_generator = ["-G", "MinGW Makefiles"]
        x264_platform = ["--host=x86_64-w64-mingw32"]
        cxx_runtime = "-Wl,-Bstatic -lstdc++ -Wl,-Bdynamic"
    elif args.platform == "windows-arm64":
        cross = "aarch64-w64-mingw32-"
        cmake_generator = [
            "-DCMAKE_SYSTEM_NAME=Windows", "-DCMAKE_SYSTEM_PROCESSOR=aarch64",
            f"-DCMAKE_C_COMPILER={cross}clang", f"-DCMAKE_CXX_COMPILER={cross}clang++",
            f"-DCMAKE_RC_COMPILER={cross}windres",
        ]
        x264_platform = ["--host=aarch64-w64-mingw32", f"--cross-prefix={cross}", "--disable-asm"]
        cxx_runtime = "-Wl,-Bstatic -lc++ -lunwind -Wl,-Bdynamic"

    env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(args.work))
    run(shell, "./configure", *x264_platform, "--enable-static", "--enable-pic",
        "--disable-cli", "--disable-opencl", f"--prefix={prefix.as_posix()}", cwd=x264, env=env)
    run("make", "-j", str(args.jobs), "install", cwd=x264)

    def cmake_install(name, source, *options):
        build_dir = str(args.work / f"{name}-build")
        run("cmake", "-S", str(source), "-B", build_dir, *cmake_generator,
            "-DCMAKE_POLICY_VERSION_MINIMUM=3.5", "-DCMAKE_BUILD_TYPE=Release",
            "-DCMAKE_POSITION_INDEPENDENT_CODE=ON", f"-DCMAKE_INSTALL_PREFIX={prefix.as_posix()}",
            *options)
        run("cmake", "--build", build_dir, "--parallel", str(args.jobs))
        run("cmake", "--install", build_dir)

    x265 = sources["x265"]
    # This GitHub source archive has no checkout metadata. Supply x265's archive version file.
    (x265 / "x265Version.txt").write_text("releasetag: 4.1\nreleasetagdistance: 0\n"
                                         f"repositorychangeset: {pins['x265']['root'][5:]}\n")
    config = x265 / "source/CMakeLists.txt"
    cmake = re.sub(r"^.*cmake_policy\(SET CMP(?:0025|0054) OLD\).*$\n", "",
                   config.read_text(), flags=re.MULTILINE)
    if args.platform == "macos":
        # The pinned x265 only recognizes upstream Clang. AppleClang needs the
        # same compiler setup, including the NEON declarations on Apple Silicon.
        cmake = cmake.replace(
            'if(${CMAKE_CXX_COMPILER_ID} STREQUAL "Clang")',
            'if(CMAKE_CXX_COMPILER_ID MATCHES "^(Apple)?Clang$")',
        )
    config.write_text(cmake)
    x265_platform = ["-DENABLE_ASSEMBLY=OFF"] if args.platform == "windows-arm64" else []
    cmake_install("x265", x265 / "source", "-DENABLE_CLI=OFF", "-DENABLE_SHARED=OFF",
                  "-DENABLE_LIBNUMA=OFF", *x265_platform)
    cmake_install("snappy", sources["snappy"], "-DBUILD_SHARED_LIBS=OFF",
                  "-DSNAPPY_BUILD_TESTS=OFF", "-DSNAPPY_BUILD_BENCHMARKS=OFF")

    pkg_dir = prefix / "lib/pkgconfig"
    x265_pc = pkg_dir / "x265.pc"
    # x265's C++ dependency must use the selected toolchain's runtime.
    contents = x265_pc.read_text()
    if args.platform == "macos":
        # Clang supplies the Darwin system and compiler libraries itself. Paths
        # from CMake's compiler probe can make pkg-config's static link fail.
        contents = re.sub(r"^Libs\.private:.*$", "Libs.private: -lc++", contents, flags=re.MULTILINE)
    else:
        contents = re.sub(r"^Libs\.private: *(.*)$",
                          lambda line: "Libs.private: " + line[1].replace("-lstdc++", "") + " " + cxx_runtime,
                          contents, flags=re.MULTILINE)
    x265_pc.write_text(contents)
    (pkg_dir / "snappy.pc").write_text(
        "prefix=${pcfiledir}/../..\nName: snappy\nDescription: Snappy compression library\n"
        "Version: 1.2.2\nCflags: -I${prefix}/include\n"
        f"Libs: -L${{prefix}}/lib -lsnappy\nLibs.private: {cxx_runtime}\n"
    )
    configure = args.ffmpeg / "configure"
    original = "require libsnappy snappy-c.h snappy_compress -lsnappy -lstdc++"
    replacement = 'require_pkg_config libsnappy snappy "snappy-c.h" snappy_compress'
    contents = configure.read_text()
    if original in contents:
        configure.write_text(contents.replace(original, replacement), newline="\n")
    elif replacement not in contents:
        raise ValueError("Unrecognized FFmpeg Snappy configure check")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=["windows-x64", "windows-arm64", "macos"])
    parser.add_argument("ffmpeg", type=lambda path: Path(path).resolve())
    parser.add_argument("downloads", type=lambda path: Path(path).resolve())
    parser.add_argument("work", type=lambda path: Path(path).resolve())
    parser.add_argument("jobs", type=int)
    parser.add_argument("--pin", type=Path, default=Path(__file__).with_name("source-build.json"))
    build(parser.parse_args())
