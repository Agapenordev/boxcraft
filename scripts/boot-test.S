# Original BoxCraft smoke guest. BIOS loads this sector at 0000:7c00.
# Write a text-mode banner, wait briefly, then request Q35 ACPI power off.
.code16
.global _start
_start:
    cld
    movw $0xb800, %ax
    movw %ax, %es
    xorw %di, %di
    xorw %ax, %ax
    movw %ax, %ds
    movw $message, %si
    movb $0x2f, %ah
next:
    lodsb
    testb %al, %al
    jz stop
    stosw
    jmp next
stop:
    movw $0x8600, %ax
    movw $0x60, %cx
    xorw %dx, %dx
    int $0x15
    movw $0x604, %dx
    movw $0x2000, %ax
    outw %ax, %dx
    hlt
message:
    .asciz "  BoxCraft ISO boot succeeded  "
.org 510
.word 0xaa55
.org 2048
