#!/usr/bin/env python3
"""Packs a user's own compiled carriers and vanilla resource pack into one zip for the iOS app.

An IPA built without assets shows an import screen on first launch. Choose the zip this writes
in the Files app there and the app unpacks it into its own storage, so the IPA itself never
carries Mojang-derived files. The zip holds `<local>/assets/compiled/**` and the installed
vanilla pack at the same `.local`-relative paths `add-assets.py` injects.
"""

import argparse
import json
from pathlib import Path
import stat
import sys
import zipfile


ROOT = Path(__file__).resolve().parents[2]
VANILLA_SOURCE = ROOT / "assets/vanilla-source.json"
COMPILED = "assets/compiled"


class AssetError(Exception):
    """A missing input or refused output, reported without a traceback."""


def installed_pack_dir(pack):
    """The pack's directory below a resource root, as `VanillaSource::installed_pack_dir` builds it."""
    cache = json.loads(VANILLA_SOURCE.read_text(encoding="utf-8"))["cache_dir"]
    return f"{cache.removeprefix('.local/')}/{pack}"


def source_dirs(local):
    """The `.local`-relative directories to pack, each required to hold at least one file."""
    dirs = [COMPILED, installed_pack_dir("resource_pack")]
    for relative in dirs:
        directory = local / relative
        if not directory.is_dir() or not any(path.is_file() for path in directory.rglob("*")):
            raise AssetError(
                f"missing {directory}: run `make assets` in the checkout to compile the carriers "
                "and install the vanilla resource pack"
            )
    return dirs


def pack_assets(local, out, force=False):
    """Writes `out`. Returns the number of files packed."""
    if out.exists() and not force:
        raise AssetError(f"{out} exists; pass --force to replace it")
    dirs = source_dirs(local)
    packed = 0
    partial = out.with_name(out.name + ".tmp")
    try:
        with zipfile.ZipFile(partial, "w", zipfile.ZIP_DEFLATED) as archive:
            for relative in dirs:
                for path in sorted((local / relative).rglob("*")):
                    if not path.is_file():
                        continue
                    entry = zipfile.ZipInfo.from_file(
                        path, path.relative_to(local).as_posix(), strict_timestamps=False
                    )
                    entry.external_attr = (stat.S_IFREG | 0o644) << 16
                    entry.create_system = 3
                    entry.compress_type = zipfile.ZIP_DEFLATED
                    with path.open("rb") as reader, archive.open(entry, "w") as writer:
                        while chunk := reader.read(1 << 20):
                            writer.write(chunk)
                    packed += 1
        partial.replace(out)
    except BaseException:
        partial.unlink(missing_ok=True)
        raise
    return packed


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--local", type=Path, default=ROOT / ".local", help="checkout .local directory")
    parser.add_argument(
        "--out", type=Path, default=Path("Cinnabar-assets.zip"), help="output zip (default: Cinnabar-assets.zip)"
    )
    parser.add_argument("--force", action="store_true", help="replace an existing output")
    args = parser.parse_args(argv)
    try:
        packed = pack_assets(args.local, args.out, args.force)
    except AssetError as error:
        print(f"pack-assets: {error}", file=sys.stderr)
        return 1
    print(f"{args.out} ({args.out.stat().st_size / (1 << 20):.1f} MiB, {packed} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
