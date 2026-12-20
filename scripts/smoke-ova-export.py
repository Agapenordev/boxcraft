#!/usr/bin/env python3
"""Round-trip a cold exported OVA and compare current disk sectors."""
import json
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
from xml.etree import ElementTree

OVF = "{http://schemas.dmtf.org/ovf/envelope/1}"
RASD = "{http://schemas.dmtf.org/wbem/wscim/1/cim-schema/2/CIM_ResourceAllocationSettingData}"
VBOX = "{http://www.virtualbox.org/ovf/machine}"


def main(cli):
    name = "Export & round trip"
    with tempfile.TemporaryDirectory(prefix="boxcraft-ova-export-") as tmp:
        root = Path(tmp)
        library = root / "source.json"
        base = [cli, "--library", str(library)]
        raw = root / "source.raw"
        raw.write_bytes(bytes(4096))
        ovf = root / "source.ovf"
        ovf.write_text("""<Envelope xmlns="http://schemas.dmtf.org/ovf/envelope/1"
             xmlns:o="http://schemas.dmtf.org/ovf/envelope/1">
  <References><File o:id="file1" o:href="source.raw" o:size="4096"/></References>
  <DiskSection><Disk o:diskId="disk1" o:fileRef="file1" o:format="raw" o:capacity="4096"/></DiskSection>
  <VirtualSystem o:id="vm"><Name>Source</Name></VirtualSystem>
</Envelope>""", encoding="utf-8")
        result = json.loads(subprocess.check_output([
            *base, "import-appliance", ovf, "--name", name, "--architecture", "x86_64",
            "--firmware", "bios", "--trust-source",
        ], text=True))
        machine_id = result["id"]
        config = result["machine"]["config"]
        source = root / "source.json.machines" / machine_id / "disk.qcow2"
        subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -P 0x31 0 64k", source], check=True)
        subprocess.run(["qemu-img", "snapshot", "-c", "before", source], check=True)
        subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -P 0x6a 0 64k", source], check=True)
        before = library.read_bytes()
        disk_before = source.read_bytes()

        archive = root / "machine.ova"
        exported = json.loads(subprocess.check_output(
            [*base, "export-appliance", machine_id, archive], text=True,
        ))
        assert exported["format"] == "ova" and Path(exported["appliance"]) == archive
        assert archive.stat().st_mode & 0o077 == 0
        with tarfile.open(archive, "r:") as bundle:
            assert bundle.getnames() == ["appliance.ovf", "disk.vmdk"]
            assert all(member.isfile() for member in bundle)
            descriptor = ElementTree.fromstring(bundle.extractfile("appliance.ovf").read())
            machine = descriptor.find(OVF + "VirtualSystem")
            assert machine.findtext(OVF + "Name") == name
            assert machine.findtext(OVF + "OperatingSystemSection/" + VBOX + "OSType") == "Other_64"
            items = machine.find(OVF + "VirtualHardwareSection").findall(OVF + "Item")
            quantities = {
                item.findtext(RASD + "ResourceType"): item.findtext(RASD + "VirtualQuantity")
                for item in items
            }
            assert quantities["3"] == str(config["cpus"])
            assert quantities["4"] == str(config["memory_mib"])
            assert "10" not in quantities
            image = root / "compressed.vmdk"
            image.write_bytes(bundle.extractfile("disk.vmdk").read())
        subprocess.run(["qemu-img", "compare", "-q", "-f", "qcow2", "-F", "vmdk", source, image], check=True)

        reimported = json.loads(subprocess.check_output([
            cli, "--library", str(root / "target.json"), "import-appliance", archive,
            "--architecture", "x86_64", "--firmware", "bios", "--trust-source",
        ], text=True))
        new_id = reimported["id"]
        round_trip = root / "target.json.machines" / new_id / "disk.qcow2"
        subprocess.run(["qemu-img", "compare", "-q", "-f", "qcow2", "-F", "qcow2", source, round_trip], check=True)
        assert json.loads(subprocess.check_output(
            ["qemu-img", "info", "--output=json", "-f", "qcow2", round_trip], text=True,
        )).get("snapshots", []) == []

        first_export = archive.read_bytes()
        refused = subprocess.run(
            [*base, "export-appliance", machine_id, archive], capture_output=True, text=True,
        )
        assert refused.returncode != 0 and archive.read_bytes() == first_export
        assert library.read_bytes() == before and source.read_bytes() == disk_before
    print("OVA export preserved the current sectors and hardware metadata, reimported offline, and refused overwrite.")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()))

