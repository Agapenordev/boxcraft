#!/usr/bin/env python3
"""Verify atomic multi-disk + hardware-metadata checkpoints end to end through boxcraft-cli
and a real booted x86 guest reading and modifying both attached virtual disks via BIOS INT 13h.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

os.environ["BOXCRAFT_CONFIG_DIR"] = ""
cli = Path(sys.argv[1]).resolve()


def make_boot_sector(mutate: bool) -> bytes:
    """16-bit real-mode boot sector (loaded at 0x7C00) with NO external binary dependencies:
    - If `mutate`, writes 'X' to sector 1 of drive 0x80 and 'Y' to sector 0 of drive 0x81 via INT 13h AH=03h.
    - Reads sector 1 of drive 0x80 and sector 0 of drive 0x81 via INT 13h AH=02h into 0x7E00 / 0x8000,
      writes both marker bytes to QEMU's debugcon port 0xE9, and halts.
    """
    code = bytearray()
    # xor ax, ax; mov ds, ax; mov es, ax; mov ss, ax; mov sp, 0x7c00
    code += bytes([0x31, 0xC0, 0x8E, 0xD8, 0x8E, 0xC0, 0x8E, 0xD0, 0xBC, 0x00, 0x7C])

    if mutate:
        # Fill 0x8200 with 'X' (0x58), write 1 sector to drive 0x80 LBA 1 (CHS 0/0/2)
        code += bytes([
            0xBF, 0x00, 0x82,        # mov di, 0x8200
            0xB9, 0x00, 0x02,        # mov cx, 512
            0xB0, ord("X"),          # mov al, 'X'
            0xF3, 0xAA,              # rep stosb
            0xBB, 0x00, 0x82,        # mov bx, 0x8200
            0xB8, 0x01, 0x03,        # mov ax, 0x0301 (write 1 sector)
            0xB9, 0x02, 0x00,        # mov cx, 0x0002 (cyl 0, sector 2)
            0xBA, 0x80, 0x00,        # mov dx, 0x0080 (head 0, drive 0x80)
            0xCD, 0x13,              # int 0x13
            # Fill 0x8200 with 'Y' (0x59), write 1 sector to drive 0x81 LBA 0 (CHS 0/0/1)
            0xBF, 0x00, 0x82,        # mov di, 0x8200
            0xB9, 0x00, 0x02,        # mov cx, 512
            0xB0, ord("Y"),          # mov al, 'Y'
            0xF3, 0xAA,              # rep stosb
            0xBB, 0x00, 0x82,        # mov bx, 0x8200
            0xB8, 0x01, 0x03,        # mov ax, 0x0301 (write 1 sector)
            0xB9, 0x01, 0x00,        # mov cx, 0x0001 (cyl 0, sector 1)
            0xBA, 0x81, 0x00,        # mov dx, 0x0081 (head 0, drive 0x81)
            0xCD, 0x13,              # int 0x13
        ])

    # Read sector 1 (CHS 0/0/2) of drive 0x80 into 0x7E00, emit byte [0x7E00] to port 0xE9
    code += bytes([
        0xBB, 0x00, 0x7E,            # mov bx, 0x7E00
        0xB8, 0x01, 0x02,            # mov ax, 0x0201 (read 1 sector)
        0xB9, 0x02, 0x00,            # mov cx, 0x0002 (cyl 0, sector 2)
        0xBA, 0x80, 0x00,            # mov dx, 0x0080 (head 0, drive 0x80)
        0xCD, 0x13,                  # int 0x13
        0xA0, 0x00, 0x7E,            # mov al, [0x7E00]
        0xE6, 0xE9,                  # out 0xE9, al
    ])
    # Read sector 0 (CHS 0/0/1) of drive 0x81 into 0x8000, emit byte [0x8000] to port 0xE9, halt
    code += bytes([
        0xBB, 0x00, 0x80,            # mov bx, 0x8000
        0xB8, 0x01, 0x02,            # mov ax, 0x0201 (read 1 sector)
        0xB9, 0x01, 0x00,            # mov cx, 0x0001 (cyl 0, sector 1)
        0xBA, 0x81, 0x00,            # mov dx, 0x0081 (head 0, drive 0x81)
        0xCD, 0x13,                  # int 0x13
        0xA0, 0x00, 0x80,            # mov al, [0x8000]
        0xE6, 0xE9,                  # out 0xE9, al
        0xFA, 0xF4, 0xEB, 0xFD,      # cli; hlt; jmp $
    ])
    assert len(code) <= 510
    sector = bytearray(512)
    sector[: len(code)] = code
    sector[510:512] = b"\x55\xaa"
    return bytes(sector)


def write_raw_into_qcow2(tmp: Path, qcow2: Path, raw_bytes: bytes) -> None:
    patch = tmp / "patch.raw"
    overlay = tmp / "overlay.qcow2"
    patch.write_bytes(raw_bytes)
    overlay.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2", "-b", str(qcow2), str(overlay)], check=True)
    subprocess.run(["qemu-img", "convert", "-n", "-f", "raw", "-O", "qcow2", str(patch), str(overlay)], check=True)
    subprocess.run(["qemu-img", "commit", "-q", "-f", "qcow2", str(overlay)], check=True)
    overlay.unlink(missing_ok=True)


with tempfile.TemporaryDirectory(prefix="boxcraft-multidisk-snap-") as tmp_str:
    root = Path(tmp_str)
    library = root / "lab.json"
    launch = [str(cli), "--library", str(library)]

    created = json.loads(subprocess.check_output([
        *launch, "create", "Multi-disk lab",
        "--architecture", "x86_64", "--firmware", "bios",
        "--cpus", "1", "--memory-mib", "512", "--disk-gib", "1", "--network", "disconnected",
    ]))
    ident = created["id"]
    subprocess.run([*launch, "disk", ident, "--engine", "qemu"], check=True, stdout=subprocess.DEVNULL)
    added = json.loads(subprocess.check_output([*launch, "data-disk", ident, "--add", "1"]))
    data_id = added["data_disks"][0]["id"]

    vm_dir = root / "lab.json.machines" / ident
    sys_img = vm_dir / "disk.qcow2"
    data_img = vm_dir / f"data-{data_id}.qcow2"

    # Seed system disk (boot sector + sector 1 = 'S') and data disk (sector 0 = 'D').
    write_raw_into_qcow2(root, sys_img, make_boot_sector(False) + bytes([ord("S")]) * 512)
    write_raw_into_qcow2(root, data_img, bytes([ord("D")]) * 512)

    qemu = shutil.which("qemu-system-x86_64")

    def read_raw_sector(img: Path, offset: int) -> bytes:
        raw = root / "inspect.raw"
        raw.unlink(missing_ok=True)
        subprocess.run(
            ["qemu-img", "convert", "-f", "qcow2", "-O", "raw", str(img), str(raw)],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        with raw.open("rb") as fh:
            fh.seek(offset)
            return fh.read(512)

    def boot_and_observe(expected: bytes) -> None:
        if qemu is None:
            print("qemu-system-x86_64 not found; verifying restored sectors directly via qemu-img")
            sys_sector = read_raw_sector(sys_img, 512)
            data_sector = read_raw_sector(data_img, 0)
            actual = bytes([sys_sector[0], data_sector[0]])
            assert actual == expected, f"expected {expected!r}, got {actual!r}"
            assert sys_sector == bytes([expected[0]]) * 512
            assert data_sector == bytes([expected[1]]) * 512
            return
        log = root / "debugcon.bin"
        log.unlink(missing_ok=True)
        vm = subprocess.Popen(
            [
                qemu, "-machine", "pc,accel=tcg", "-m", "64", "-display", "none",
                "-serial", "none", "-monitor", "none", "-debugcon", f"file:{log}",
                "-drive", f"file={sys_img},format=qcow2,if=ide,index=0",
                "-drive", f"file={data_img},format=qcow2,if=ide,index=1",
                "-no-reboot",
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        try:
            for _ in range(120):
                if log.exists() and len(log.read_bytes()) >= len(expected):
                    actual = log.read_bytes()[: len(expected)]
                    assert actual == expected, f"expected {expected!r}, got {actual!r}"
                    return
                if vm.poll() is not None:
                    break
                time.sleep(0.1)
            vm.terminate()
            try:
                _, stderr_bytes = vm.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                vm.kill()
                _, stderr_bytes = vm.communicate()
            err = (stderr_bytes or b"").decode("utf-8", "replace")
            raise AssertionError(f"guest did not emit {expected!r}; stderr={err}")
        finally:
            if vm.poll() is None:
                vm.terminate()
                try:
                    vm.communicate(timeout=5)
                except subprocess.TimeoutExpired:
                    vm.kill()
                    vm.communicate()

    boot_and_observe(b"SD")

    # Save atomic checkpoint `Clean` covering both disks and hardware settings (1 CPU, 512 MiB).
    subprocess.run([*launch, "snapshot", ident, "create", "Clean"], check=True, stdout=subprocess.DEVNULL)

    # Removing a data disk covered by `Clean` must be refused cleanly.
    refused = subprocess.run(
        [*launch, "data-disk", ident, "--remove", data_id, "--confirm"],
        capture_output=True, text=True,
    )
    assert refused.returncode != 0 and "snapshots" in refused.stderr, refused.stderr

    # Change machine hardware settings and have the booted guest mutate BOTH disks to 'X' and 'Y'.
    subprocess.run([*launch, "edit", ident, "--cpus", "2", "--memory-mib", "1024"], check=True, stdout=subprocess.DEVNULL)
    if qemu is not None:
        write_raw_into_qcow2(root, sys_img, make_boot_sector(True))
        boot_and_observe(b"XY")
    else:
        write_raw_into_qcow2(root, sys_img, make_boot_sector(False) + bytes([ord("X")]) * 512)
        write_raw_into_qcow2(root, data_img, bytes([ord("Y")]) * 512)

    # Restore `Clean`: both disks and the machine's CPU/RAM settings must roll back atomically.
    subprocess.run([*launch, "snapshot", ident, "restore", "Clean", "--confirm"], check=True, stdout=subprocess.DEVNULL)
    cfg = json.loads(subprocess.check_output([*launch, "config", ident]))["config"]
    assert (cfg["cpus"], cfg["memory_mib"]) == (1, 512), cfg
    boot_and_observe(b"SD")
