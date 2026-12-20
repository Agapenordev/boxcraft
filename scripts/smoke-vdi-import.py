#!/usr/bin/env python3
"""Compare fixed and dynamic VDI copies from an independent fixture writer."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

cli = Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory(prefix="boxcraft-vdi-import-") as tmp:
    root = Path(tmp)
    library = root / "library.json"
    raw = root / "guest.raw"
    raw.write_bytes(bytes(range(256)) * 4096 + bytes(1024 * 1024))
    base = [cli, "--library", library, "import-disk"]
    flags = ["--architecture", "x86_64", "--firmware", "bios"]
    for option in ("off", "on"):
        source = root / f"guest-{option}.vdi"
        subprocess.run(["qemu-img", "convert", "-f", "raw", "-O", "vdi", "-o", f"static={option}", raw, source], check=True)
        original = source.read_bytes()
        result = json.loads(subprocess.check_output([*base, source, *flags]))
        assert result["machine"]["config"]["network"] == "disconnected"
        assert result["machine"]["disk"]["gib"] == 1
        converted = root / "library.json.machines" / result["id"] / "disk.qcow2"
        subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", raw, converted], check=True)
        assert source.read_bytes() == original
        before_failure = library.read_bytes()
        linked = root / "linked.vdi"
        linked.write_bytes(original[:424] + b"\x01" + original[425:])
        assert subprocess.run([*base, linked, *flags], capture_output=True).returncode != 0
        assert library.read_bytes() == before_failure
print("Dynamic and fixed VirtualBox VDI copied without booting or changing the input")
