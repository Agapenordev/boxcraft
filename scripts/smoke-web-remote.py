#!/usr/bin/env python3
"""Verify `boxcraft-server web` live preview change-digest polling (`if_none_match` / `unchanged`)
and independently granted remote guest input (`--allow-input`) end to end over loopback HTTP.
"""
import argparse
import base64
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import time
import urllib.request

os.environ["BOXCRAFT_CONFIG_DIR"] = ""
NO_PROXY_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def make_vga_key_boot_sector() -> bytes:
    """Real-mode x86 boot sector: enters 320x200x256 VGA mode 0x13 (no blinking cursor), fills
    0xA000:0000 with solid palette color 1 (blue), waits for a key via BIOS INT 16h AH=00h, and
    repaints the entire screen with a new solid palette color (+3) on each key press.
    """
    code = bytes([
        0x31, 0xC0,              # xor ax, ax
        0x8E, 0xD8,              # mov ds, ax
        0x8E, 0xD0,              # mov ss, ax
        0xBC, 0x00, 0x7C,        # mov sp, 0x7c00
        0xFC,                    # cld
        0xB8, 0x13, 0x00,        # mov ax, 0x0013 (VGA 320x200x256, cursorless)
        0xCD, 0x10,              # int 0x10
        0xB8, 0x00, 0xA0,        # mov ax, 0xA000
        0x8E, 0xC0,              # mov es, ax
        0xB2, 0x01,              # mov dl, 1
        # paint_loop (+0..+18):
        0x31, 0xFF,              # xor di, di
        0xB9, 0x00, 0xFA,        # mov cx, 64000
        0x88, 0xD0,              # mov al, dl
        0xF3, 0xAA,              # rep stosb
        0x31, 0xC0,              # xor ax, ax (INT 16h AH=00h wait key)
        0xCD, 0x16,              # int 0x16
        0x80, 0xC2, 0x03,        # add dl, 3
        0xEB, 0xEE,              # jmp short paint_loop (-18)
    ])
    sector = bytearray(512)
    sector[: len(code)] = code
    sector[510:512] = b"\x55\xaa"
    return bytes(sector)


def write_boot_sector_into_qcow2(work: Path, qcow2: Path, boot_sector: bytes) -> None:
    patch = work / "boot.raw"
    overlay = work / "overlay.qcow2"
    patch.write_bytes(boot_sector)
    overlay.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2", "-b", str(qcow2), str(overlay)], check=True)
    subprocess.run(["qemu-img", "convert", "-n", "-f", "raw", "-O", "qcow2", str(patch), str(overlay)], check=True)
    subprocess.run(["qemu-img", "commit", "-q", "-f", "qcow2", str(overlay)], check=True)
    overlay.unlink(missing_ok=True)


def rpc(url: str, token: str, operation: str, **fields):
    body = json.dumps({"version": 1, "command": {"operation": operation, **fields}}).encode()
    req = urllib.request.Request(
        url,
        data=body,
        method="POST",
        headers={
            "Content-Type": "application/json",
            "Authorization": f"Bearer {token}",
        },
    )
    with NO_PROXY_OPENER.open(req, timeout=15) as resp:
        raw = resp.read()
    reply = json.loads(raw)
    assert reply["version"] == 1, reply
    return reply["result"], len(raw)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("server", type=Path)
    parser.add_argument("--skip-no-kvm", action="store_true")
    args = parser.parse_args()

    cli = args.cli.resolve(strict=True)
    server = args.server.resolve(strict=True)
    work = Path(tempfile.mkdtemp(prefix="boxcraft-web-remote-smoke-")).resolve(strict=True)
    library = work / "lab.json"
    token_file = work / "token"
    server_log_path = work / "server.log"
    srv = None
    srv_log_fh = None
    launch_attempted = False
    failed_to_stop = False
    machine_id = None

    def local(*cmd):
        out = subprocess.check_output([str(cli), "--library", str(library), *cmd], text=True, timeout=30)
        return json.loads(out)

    def stop_server():
        nonlocal srv, srv_log_fh
        if srv is not None and srv.poll() is None:
            srv.terminate()
            try:
                srv.wait(timeout=5)
            except subprocess.TimeoutExpired:
                srv.kill()
                srv.wait()
        srv = None
        if srv_log_fh is not None:
            srv_log_fh.close()
            srv_log_fh = None

    def start_server(*extra_flags):
        nonlocal srv, srv_log_fh
        stop_server()
        ready_file = work / "server.ready"
        ready_file.unlink(missing_ok=True)
        srv_log_fh = server_log_path.open("a", encoding="utf-8")
        srv = subprocess.Popen(
            [
                str(server), "web",
                "--listen", "127.0.0.1:0",
                "--library", str(library),
                "--token-file", str(token_file),
                *extra_flags,
            ],
            stdout=ready_file.open("w", encoding="utf-8"),
            stderr=srv_log_fh,
            text=True,
        )
        deadline = time.monotonic() + 10.0
        line = ""
        while time.monotonic() < deadline:
            if ready_file.exists():
                text = ready_file.read_text(encoding="utf-8").strip()
                if text:
                    line = text.splitlines()[0]
                    break
            if srv.poll() is not None:
                break
            time.sleep(0.05)
        assert line, f"server failed to publish listening info: {server_log_path.read_text(encoding='utf-8', errors='replace')}"
        info = json.loads(line)
        tok = token_file.read_text(encoding="utf-8").strip()
        return info["rpc"], tok, info

    try:
        machine_id = local(
            "create", "Web Console Fixture",
            "--architecture", "x86_64", "--firmware", "bios",
            "--cpus", "1", "--memory-mib", "256", "--disk-gib", "1", "--network", "disconnected",
        )["id"]

        # 1. Power + preview WITHOUT `--allow-input` must refuse remote guest input on every platform.
        rpc_url, token, info = start_server("--allow-power", "--allow-preview")
        assert info["allow_power"] and info["allow_preview"] and not info["allow_input"], info
        host_res, _ = rpc(rpc_url, token, "host")
        ops = host_res["Ok"]["operations"]
        assert ops["preview"] == ops["managed_state"] and not ops["input"] and not ops["interactive_console"], ops
        denied_input, _ = rpc(rpc_url, token, "send_key", id=machine_id, key="enter", confirm=False)
        assert "not enabled" in denied_input["Err"], denied_input

        # Check whether this host can start an x86_64 QEMU disk guest.
        sys_name, arch = platform.system(), platform.machine()
        kvm = Path("/dev/kvm")
        if sys_name == "Linux":
            if arch != "x86_64" or not kvm.is_char_device():
                if args.skip_no_kvm:
                    print("::warning::SKIPPED live guest preview/input smoke: no Linux x86_64 /dev/kvm device.")
                    return
                raise RuntimeError("Linux live guest check requires x86_64 with /dev/kvm")
            assert os.access(kvm, os.R_OK | os.W_OK), "Runner account cannot access /dev/kvm"
        if not ops["start_from_disk"] or shutil.which("qemu-system-x86_64") is None or shutil.which("qemu-img") is None:
            if args.skip_no_kvm:
                print("::warning::SKIPPED live guest preview/input smoke: host cannot start x86_64 QEMU disk guests.")
                return
            raise RuntimeError("start_from_disk, qemu-system-x86_64, and qemu-img are required")

        local("disk", machine_id, "--engine", "qemu")
        disk = library.with_name("lab.json.machines") / machine_id / "disk.qcow2"
        write_boot_sector_into_qcow2(work, disk, make_vga_key_boot_sector())

        # 2. Restart with `--allow-power --allow-preview --allow-input` and drive the live guest.
        rpc_url, token, info = start_server("--allow-power", "--allow-preview", "--allow-input")
        assert info["allow_input"], info
        host_res, _ = rpc(rpc_url, token, "host")
        assert host_res["Ok"]["operations"]["interactive_console"] is True, host_res

        unconfirmed, _ = rpc(rpc_url, token, "send_key", id=machine_id, key="Ctrl+Alt+Shift+Del", confirm=False)
        assert "confirm" in unconfirmed["Err"].lower(), unconfirmed
        multiline_text, _ = rpc(rpc_url, token, "type_text", id=machine_id, text="echo hi\n")
        assert "Err" in multiline_text, multiline_text

        launch_attempted = True
        started, _ = rpc(rpc_url, token, "start", id=machine_id)
        assert started["Ok"]["state"] == "running", started

        # Wait until the guest enters VGA mode 0x13 and paints uniform blue.
        first_frame = None
        full_wire_bytes = 0
        deadline = time.monotonic() + 20.0
        while time.monotonic() < deadline:
            res, full_wire_bytes = rpc(rpc_url, token, "preview", id=machine_id)
            if "Ok" in res:
                frame = res["Ok"]
                rgb = base64.b64decode(frame["rgb_base64"])
                mid = (frame["height"] // 2 * frame["width"] + frame["width"] // 2) * 3
                r, g, b = rgb[mid], rgb[mid + 1], rgb[mid + 2]
                if b > r + 60 and b > g + 60:
                    first_frame = frame
                    break
            time.sleep(0.25)
        assert first_frame is not None, "guest did not settle on VGA blue screen"
        digest_1 = first_frame["digest"]
        assert len(digest_1) == 32 and not first_frame["unchanged"], first_frame
        assert first_frame["source_width"] >= first_frame["width"] > 0

        # Conditional `if_none_match` poll on the settled screen omits pixel data (< 512 bytes on wire).
        same_res, same_wire_bytes = rpc(rpc_url, token, "preview", id=machine_id, if_none_match=digest_1)
        same = same_res["Ok"]
        assert same["unchanged"] is True and same["rgb_base64"] == "" and same["digest"] == digest_1, same
        assert same_wire_bytes < 512 and same_wire_bytes < full_wire_bytes // 10, (same_wire_bytes, full_wire_bytes)

        # Send a remote keystroke (`a`): BIOS INT 16h wakes up and repaints the screen red (palette index 4).
        sent, _ = rpc(rpc_url, token, "send_key", id=machine_id, key="a", confirm=False)
        assert sent["Ok"]["sent"] == "a", sent

        changed_frame = None
        deadline = time.monotonic() + 10.0
        while time.monotonic() < deadline:
            res, _ = rpc(rpc_url, token, "preview", id=machine_id, if_none_match=digest_1)
            frame = res["Ok"]
            if not frame["unchanged"]:
                rgb = base64.b64decode(frame["rgb_base64"])
                mid = (frame["height"] // 2 * frame["width"] + frame["width"] // 2) * 3
                r, g, b = rgb[mid], rgb[mid + 1], rgb[mid + 2]
                if r > b + 60 and frame["digest"] != digest_1:
                    changed_frame = frame
                    break
            time.sleep(0.2)
        assert changed_frame is not None, "remote keystroke did not change the guest VGA framebuffer"

        # Send a pointer click mapped to the center of the guest's native display.
        cx = changed_frame["source_width"] // 2
        cy = changed_frame["source_height"] // 2
        clicked, _ = rpc(rpc_url, token, "click", id=machine_id, x=cx, y=cy, button="left", count=1)
        assert clicked["Ok"]["clicked"] == [cx, cy], clicked

        # Power off with confirmation and verify status reaches `off`.
        off_res, _ = rpc(rpc_url, token, "power", id=machine_id, action="off", confirm=True)
        assert "Ok" in off_res, off_res
        deadline = time.monotonic() + 15.0
        while time.monotonic() < deadline:
            st, _ = rpc(rpc_url, token, "status", id=machine_id)
            if st["Ok"]["state"] == "off":
                launch_attempted = False
                break
            time.sleep(0.2)
        assert not launch_attempted, "guest did not reach off state"
        print("Live remote preview change-digest and scoped remote guest input smoke passed.", flush=True)
    finally:
        stop_server()
        if launch_attempted and machine_id is not None:
            try:
                if local("status", machine_id)["state"] != "off":
                    local("power", machine_id, "off", "--confirm")
                deadline = time.monotonic() + 15.0
                while time.monotonic() < deadline:
                    if local("status", machine_id)["state"] == "off":
                        break
                    time.sleep(0.2)
                else:
                    failed_to_stop = True
            except Exception as exc:
                failed_to_stop = True
                print(f"Retaining disposable library {work}: could not confirm shutdown ({exc}).", flush=True)
        if not failed_to_stop:
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
