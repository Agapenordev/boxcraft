#!/usr/bin/env python3
"""Verify fixed VHD import against QEMU's independent fixture writer."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

cli = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(prefix="boxcraft-vhd-import-") as tmp:
    root = Path(tmp)
    library = root / "library.json"
    raw = root / "guest.raw"
    raw.write_bytes(bytes(range(256)) * 4096 + bytes(1024 * 1024))
    base = [cli, "--library", library, "import-disk"]
    flags = ["--architecture", "x86_64", "--firmware", "bios"]
    fixed = root / "fixed.vhd"
    dynamic = root / "dynamic.vhd"
    for image, variant in ((fixed, "fixed"), (dynamic, "dynamic")):
        subprocess.run(
            ["qemu-img", "convert", "-f", "raw", "-O", "vpc", "-o", f"subformat={variant},force_size=on", raw, image],
            check=True,
        )
    original = fixed.read_bytes()
    result = json.loads(subprocess.check_output([*base, fixed, *flags, "--name", "Fixed guest"]))
    assert result["machine"]["config"]["network"] == "disconnected"
    machines = root / "library.json.machines"
    converted = machines / result["id"] / "disk.qcow2"
    subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", raw, converted], check=True)
    assert fixed.read_bytes() == original
    before_failure = library.read_bytes()
    before_dirs = sorted(machines.iterdir())
    bad_size = root / "mismatch.vhd"
    footer = bytearray(original[-512:])
    footer[48:56] = (len(original) - 1024).to_bytes(8, "big")
    footer[64:68] = bytes(4)
    footer[64:68] = ((~sum(footer)) & 0xFFFFFFFF).to_bytes(4, "big")
    bad_size.write_bytes(original[:-512] + footer)
    broken = root / "corrupt.vhd"
    broken.write_bytes(original[:-1] + bytes([original[-1] ^ 1]))
    for source, expected in (
        (dynamic, b"Dynamically allocated VHD import is not supported yet"),
        (bad_size, b"Malformed or unsupported fixed VHD disk"),
        (broken, b"Malformed or unsupported fixed VHD disk"),
    ):
        failure = subprocess.run([*base, source, *flags, "--name", source.stem], capture_output=True)
        assert failure.returncode != 0 and expected in failure.stderr, failure.stderr
        assert library.read_bytes() == before_failure
        assert sorted(machines.iterdir()) == before_dirs
print("Fixed VHD copied without booting or changing the input")
