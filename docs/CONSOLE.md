# Controlling a guest

The test for a good console is whether someone can get into a guest, operate it and get back to the host on the first try. Power controls must remain reachable even if the guest is hung. See the [lab conditions](REFERENCE-AUDIT.md).

## What we learned at the keyboard

| Moment | VirtualBox 7.2.24 | Workstation 26H2 on Linux | BoxCraft decision |
| --- | --- | --- | --- |
| Find the guest | Inventory leads to a preview, settings and a separate machine window. | A library, tabs and thumbnail toggle coexist. A powered-off tab has an editable device summary. The console replaces the summary during the run. | Retain a selectable library. Put the preview next to the hardware. Open the live display with controls in the same window. |
| Enter | The running console showed an automatic capture notice and host key at lower right. | The status line offered click or Ctrl+G. Clicking switched the message to a Ctrl+Alt release hint. | Never capture merely because boot finished. Show instructions in a fixed strip outside the framebuffer. Click to enter. |
| Leave | The Linux default was Right Ctrl. A guest menu included the host key combination. | Held Ctrl and Alt together. The status line reverted to the entry hint and menu clicks went to the host again. | Use Ctrl+Alt to leave. Release held keys and pointer buttons on focus loss, pause or navigation. Keep a clickable toolbar escape route. |
| Send special keys | The Input menu exposed a soft keyboard and special sequences. Several became unavailable while paused. | The VM menu exposed Ctrl+Alt+Del and Linux virtual terminal combinations. | A single toolbar command sends Ctrl+Alt+Del directly. Keep host-reserved combinations out of normal guest shortcuts. Add a full special-key palette later. |
| Pause | The frame dimmed, the title changed and actions dependent on a running guest became unavailable. Closing a paused guest exposed an ACPI state error. | Pause is separate from suspend. The VM log confirmed pause and unpause events when invoked via vmrun. | Indicate pause over the frozen frame. Offer Resume in place. Disable guest input and software shutdown while paused. Never infer pause from an unchanging picture. |
| Reboot or stop | Shutdown signal, forced stop and saved state have different effects. | The power submenu separated guest-aware shutdown/restart from hard reset/power-off. | Label the ACPI request **Shut down** and wait for actual exit. Explain a delayed or ignored request. Require confirmation for **Reset** and **Power off**. |
| Close | Save state was selected when the paused console closed. Cancelling left the guest paused. | Closing the tab offered background execution, power-off, suspend and cancel. We chose background and confirmed continued execution with vmrun. On reopening, the summary reported powered off even though vmrun listed the guest. | **Manager** hides the display and leaves the VM running in this process. **Show console** returns to it. Closing the application prompts before ending an embedded VM. Do not promise persistence or suspension. Reconcile provider events separately from window visibility. |
| Resize | A View menu offered full screen, scaled, seamless and per-screen resolution controls. | View separated fitting the guest from fitting the window, with autosizing and toolbar options. | Fit the framebuffer without stretching and transform pointer positions through the same rectangle. Keep a full-screen exit button visible. Dynamic guest resolution is separate future work. |
| Failure | A notification drawer covered some guest text. | A missing 3D backend produced a warning and software display continued. | Put diagnostics outside the guest image. Distinguish guest state, host input focus and display availability. |

## First implementation

The Linux desktop boots one disposable VM at a time. QEMU starts stopped. BoxCraft negotiates [QMP](https://www.qemu.org/docs/master/interop/qmp-spec.html) over child stdio and a private [RFB 3.8](https://www.rfc-editor.org/rfc/rfc6143.html) display connection, then resumes the CPUs. The display socket is inside a mode-0700 temporary directory. No TCP port is opened. The raw reader bounds dimensions, validates rectangles and replaces the previous frame. A separate control path can terminate a child even when the display stalls. The screenshot action writes the current guest pixels via craft-png to a new file in Screenshots beside the inventory. It excludes the host window and manager.

The CLI keeps a separate GTK console. Hyper-V and Apple use their own console windows. Keyboard layout coverage, OS-reserved shortcuts, secure input, high-DPI multi-monitor behavior, relative pointer games, guest clipboard, snapshots, suspension and reconnect after a manager restart require separate tests. The embedded input path currently targets a US keyboard. USB tablet input is enabled for modern guests. Legacy pointer behavior depends on guest drivers.

## What we verified in BoxCraft

On 2026-12-19 we drove a 1000 × 700 Linux desktop on an isolated X display with KVM. The library entries were test data. [The guest displays](../README.md) came from live VMs.

- **Debian 13.8** started with a 640 × 480 boot menu, then switched to the graphical installer at 1280 × 800. Arrow keys and Enter worked. In the scaled installer, clicking two language rows changed the selection to the expected languages. We stopped before installation.
- **Pause and return.** The display dimmed and stopped accepting input. The central Resume button resumed the same installer. We used Manager, checked the live preview, then returned with Show console. Cancelling Reset kept the installer open. Confirming it brought back the boot menu.
- **FreeDOS 1.4** accepted arrow keys, Enter, `ver`, `dir` and `mem`. The legacy BIOS guest reached a working shell with [a LiveCD package warning](HOSTS.md#linux). Ctrl+Alt returned control to the host. The toolbar’s Ctrl+Alt+Del rebooted FreeDOS. The boot menu ignored the ACPI request, and the console correctly continued to report Running. Cancelling close preserved the session. Confirmed power-off returned to the library, while confirming close ended both processes.
- **Capture.** The Screenshot command produced guest-only PNGs at the original pixel dimensions. We used separate application captures to show the toolbar, hints, preview and pause state. Full-screen window management, physical keyboards with other layouts and multi-monitor behavior still need desktop tests.

![The frozen Debian display during pause. A central Resume guest action stays available while reset, special keys and guest shutdown are disabled.](paused.png)

## Repeatable control checks

1. Start a trusted live image. Watch a firmware or installer menu appear before clicking. Confirm the host still has input.
2. Click a safe blank area, move the installer selection with an arrow key and check the image. Hold Ctrl+Alt to return to the host. Try losing focus while holding Shift.
3. Pause. Inspect the status, resume, then hide the console. Verify the preview updates and opening the console returns to the same boot.
4. Save a screenshot and inspect dimensions. Change window size, toggle full screen and check pointer targets at all four corners.
5. Cancel a reset and a window close. Verify the guest is still up. Confirm a reset, then request a guest shutdown. On unresponsive media confirm power-off. The original ISO must remain unchanged.
6. Run the opt-in automated transport test on Linux with a trusted x86 BIOS image.

```sh
BOXCRAFT_TEST_ISO=/path/to/installer.iso cargo test --locked -p boxcraft-host embedded_console_roundtrip -- --ignored
```
