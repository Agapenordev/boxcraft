#!/usr/bin/env python3
"""Exercise guarded appliance import and verified VDI export without booting a guest."""
import io
import json
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path


def main(cli):
    flags = ["--architecture", "x86_64", "--firmware", "bios", "--trust-source"]
    descriptor = b"""
    <Envelope xmlns="http://schemas.dmtf.org/ovf/envelope/1"
              xmlns:o="http://schemas.dmtf.org/ovf/envelope/1">
      <References><File o:id="f" o:href="disk.raw" o:size="4096"/></References>
      <DiskSection><Disk o:diskId="d" o:fileRef="f" o:format="raw" o:capacity="4096"/></DiskSection>
      <VirtualSystem o:id="vm"><Name>Appliance smoke</Name></VirtualSystem>
    </Envelope>
    """
    raw = bytes(range(256)) * 16
    with tempfile.TemporaryDirectory(prefix="boxcraft-appliance-") as tmp:
        root = Path(tmp)
        library = root / "library.json"
        ovf = root / "machine.ovf"
        ova = root / "machine.ova"
        disk = root / "disk.raw"
        ovf.write_bytes(descriptor)
        disk.write_bytes(raw)
        with tarfile.open(ova, "w", format=tarfile.USTAR_FORMAT) as tar:
            for name, data in [(ovf.name, descriptor), (disk.name, raw)]:
                member = tarfile.TarInfo(name)
                member.size = len(data)
                tar.addfile(member, io.BytesIO(data))
        sources = {p: p.read_bytes() for p in (ovf, ova, disk)}
        base = [cli, "--library", str(library)]
        ids = set()
        for source in (ovf, ova):
            result = json.loads(subprocess.check_output(
                [*base, "import-appliance", str(source), "--name", source.suffix[1:], *flags],
                text=True,
            ))
            machine = result["machine"]
            assert machine["config"]["network"] == "disconnected"
            assert machine["disk"]["gib"] == 1
            assert not machine.get("forwards")
            ids.add(result["id"])
            qcow = root / "library.json.machines" / result["id"] / "disk.qcow2"
            subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "qcow2", disk, qcow], check=True)
            vdi = root / f"{source.suffix[1:]}.vdi"
            export = [*base, "export-disk", result["id"]]
            exported = json.loads(subprocess.check_output([*export, vdi], text=True))
            assert exported == {"format": "vdi", "image": str(vdi.resolve())}
            info = json.loads(subprocess.check_output(["qemu-img", "info", "--output=json", "-f", "vdi", vdi], text=True))
            assert info["format"] == "vdi" and info["virtual-size"] == 1024 ** 3
            subprocess.run(["qemu-img", "compare", "-q", "-f", "raw", "-F", "vdi", disk, vdi], check=True)
            original = vdi.read_bytes()
            blocked = root / "blocked.vdi"
            dangling = root / "outside.vdi"
            blocked.symlink_to(dangling)
            for unsafe in [vdi, blocked, qcow.parent / "inside.vdi", root / "wrong-format.img"]:
                assert subprocess.run([*export, unsafe], capture_output=True).returncode != 0
            assert vdi.read_bytes() == original and blocked.is_symlink() and not dangling.exists()
            blocked.unlink()
            (qcow.parent / "qemu.pid").write_text("9999999")
            stopped = root / "possibly-running.vdi"
            assert subprocess.run([*export, stopped], capture_output=True).returncode != 0
            assert not stopped.exists()
            (qcow.parent / "qemu.pid").unlink()
            assert not list(root.glob(".boxcraft-vdi-*"))
        assert len(ids) == 2
        assert all(path.read_bytes() == content for path, content in sources.items())
        before = library.read_bytes()
        redirected = root / "linked.raw"
        redirected.symlink_to(disk)
        invalid = root / "bad.ovf"
        invalid.write_bytes(descriptor.replace(b"disk.raw", b"linked.raw"))
        failure = subprocess.run(
            [*base, "import-appliance", str(invalid), *flags],
            capture_output=True, text=True,
        )
        assert failure.returncode != 0 and library.read_bytes() == before
        assert {p.name for p in (root / "library.json.machines").iterdir()} == ids
    print("Both appliance formats imported and exported as VDI without booting or modifying source media.")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()))
