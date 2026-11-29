/* Helios uses the ordinary Linux x86-64 file syscalls for this probe. */
.global _start
.text
_start:
    cmpq $2, (%rsp)
    je inherited_stdio
    mov $41, %r12d
    mov $262, %eax                 /* newfstatat */
    mov $-100, %edi                /* AT_FDCWD */
    lea path(%rip), %rsi
    lea metadata(%rip), %rdx
    xor %r10d, %r10d
    syscall
    test %rax, %rax
    jne syscall_failed
    mov $46, %r12d
    cmpq $payload_length, metadata+48(%rip)
    jne fail

    mov $42, %r12d
    mov $257, %eax                 /* openat, O_RDONLY */
    mov $-100, %edi
    lea path(%rip), %rsi
    xor %edx, %edx
    syscall
    test %rax, %rax
    js fail
    mov %eax, %ebx

    inc %r12d
    xor %eax, %eax                 /* read */
    mov %ebx, %edi
    lea contents(%rip), %rsi
    mov $payload_length, %edx
    syscall
    cmp $payload_length, %rax
    jne fail
    lea contents(%rip), %rsi
    lea payload(%rip), %rdi
    mov $payload_length, %ecx
    repe cmpsb
    jne fail

    inc %r12d
    mov $8, %eax                   /* lseek, SEEK_SET */
    mov %ebx, %edi
    mov $2, %esi
    xor %edx, %edx
    syscall
    cmp $2, %rax
    jne fail
    xor %eax, %eax                 /* read selected range */
    mov %ebx, %edi
    lea contents(%rip), %rsi
    mov $4, %edx
    syscall
    cmp $4, %rax
    jne fail
    mov contents(%rip), %eax
    cmp payload+2(%rip), %eax
    jne fail

    inc %r12d
    mov $3, %eax                   /* close */
    mov %ebx, %edi
    syscall
    test %rax, %rax
    jne fail

    /* Keep this caller live through its copied CLOSE acknowledgement. */
    mov $47, %r12d
    mov $257, %eax
    mov $-100, %edi
    lea absent(%rip), %rsi
    xor %edx, %edx
    syscall
    test %rax, %rax
    jns fail

    mov $37, %r12d
    jmp fail
syscall_failed:
    neg %eax
    add $128, %eax
    mov %eax, %r12d
    jmp fail
inherited_stdio:
    mov $61, %r12d
    xor %eax, %eax
    xor %edi, %edi
    lea contents(%rip), %rsi
    mov $4, %edx
    syscall
    cmp $4, %rax
    jne fail
    cmpl $0x696c6e75, contents(%rip)
    jne fail
    inc %r12d
    mov $1, %eax
    mov $1, %edi
    lea stdout_bytes(%rip), %rsi
    mov $3, %edx
    syscall
    cmp $3, %rax
    jne fail
    inc %r12d
    mov $1, %eax
    mov $2, %edi
    lea stderr_bytes(%rip), %rsi
    mov $3, %edx
    syscall
    cmp $3, %rax
    jne fail
    mov $37, %r12d
fail:
    mov $60, %eax                  /* exit */
    mov %r12d, %edi
    syscall
    ud2

.section .rodata
path: .asciz "/boot/PROBE/DATA.TXT"
absent: .asciz "/boot/PROBE/MISSING.TXT"
stdout_bytes: .ascii "out"
stderr_bytes: .ascii "err"
payload: .ascii "Sunlight protected boot ordinary file payload\n"
.set payload_length, . - payload

.bss
.align 8
metadata: .skip 144
contents: .skip payload_length
.section .note.GNU-stack,"",@progbits
