# Original read-only BIOS guest. Require the test marker in the second sector
# before displaying the banner or requesting power-off on QEMU's Q35 chipset.
.code16
.global _start
_start:
    cli
    xorw %ax, %ax
    movw %ax, %ss
    movw $0x7c00, %sp
    movw %ax, %ds
    movw %ax, %es
    sti
    movw $0x8000, %bx
    movw $0x0201, %ax         # Read one sector from the BIOS boot drive in DL.
    movw $2, %cx
    movb $0, %dh
    int $0x13
    jc halt
    cld
    movw $0x8000, %di
    movw $256, %cx
    movw $0xa5a5, %ax
    repe scasw
    jne halt
    movw $0xb800, %ax
    movw %ax, %es
    xorw %di, %di
    movw $message, %si
    movb $0x1f, %ah
next:
    lodsb
    testb %al, %al
    jz wait
    stosw
    jmp next
wait:
.ifdef BOXCRAFT_KEYS
    # The MCP test sends F2 after a pause and resume. Ack it with a green cell.
    xorw %ax, %ax
    int $0x16
    cmpb $0x3c, %ah
    jne wait
    movw $0xb800, %ax
    movw %ax, %es
    movw $0x2f20, %es:0
.endif
    movw $0x8600, %ax
    movw $0xc0, %cx          # About 12.6 seconds for control and capture checks.
    xorw %dx, %dx
    int $0x15
    movw $0x604, %dx
    movw $0x2000, %ax
    outw %ax, %dx
halt:
    cli
    hlt
    jmp halt
message:
    .asciz "  BoxCraft disk boot succeeded. Snapshot marker restored.  "
.org 510
.word 0xaa55
