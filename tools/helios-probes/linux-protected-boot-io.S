/* Helios uses the ordinary Linux x86-64 file syscalls for this probe. */
.global _start
.text
_start:
    cmpq $2, (%rsp)
    jne ordinary_io
    mov 16(%rsp), %rax
    cmpb $'l', (%rax)
    je binding_loss
    jmp inherited_stdio
ordinary_io:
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
    jmp fail
binding_loss:
    mov $70, %r12d
    mov $257, %eax                 /* openat */
    mov $-100, %edi
    lea path(%rip), %rsi
    xor %edx, %edx
    syscall
    test %rax, %rax
    js fail
    mov %eax, %ebx

    inc %r12d
    mov $32, %eax                  /* dup */
    mov %ebx, %edi
    syscall
    test %rax, %rax
    js fail
    mov %eax, %r13d
    xor %eax, %eax                 /* consume one byte through the alias */
    mov %r13d, %edi
    lea contents(%rip), %rsi
    mov $1, %edx
    syscall
    cmp $1, %rax
    jne fail
    cmpb $'S', contents(%rip)
    jne fail
    mov $8, %eax                   /* original sees the same cursor */
    mov %ebx, %edi
    xor %esi, %esi
    mov $1, %edx
    syscall
    cmp $1, %rax
    jne fail

    inc %r12d
    movb $'R', contents(%rip)
    mov $1, %eax
    mov $1, %edi
    lea contents(%rip), %rsi
    mov $1, %edx
    syscall
    cmp $1, %rax
    jne fail
    xor %eax, %eax                 /* wait for the parent to retire VFS */
    xor %edi, %edi
    syscall
    cmp $1, %rax
    jne fail
    cmpb $'G', contents(%rip)
    jne fail

    /* These use native result translation. The current bridge maps the
       service's raw -EIO to Linux EBADF in the native sentinel window. */
    inc %r12d
    xor %eax, %eax                 /* stale read */
    mov %r13d, %edi
    lea contents(%rip), %rsi
    mov $1, %edx
    syscall
    cmp $-9, %rax
    jne fail
    mov $5, %eax                   /* stale fstat */
    mov %ebx, %edi
    lea metadata(%rip), %rsi
    syscall
    cmp $-9, %rax
    jne fail
    mov $8, %eax                   /* stale seek */
    xor %esi, %esi
    xor %edx, %edx
    syscall
    cmp $-9, %rax
    jne fail

    inc %r12d
    mov $257, %eax                 /* new openat */
    mov $-100, %edi
    lea path(%rip), %rsi
    xor %edx, %edx
    syscall
    cmp $-9, %rax
    jne fail
    inc %r12d
    mov $262, %eax                 /* newfstatat */
    mov $-100, %edi
    lea path(%rip), %rsi
    lea metadata(%rip), %rdx
    xor %r10d, %r10d
    syscall
    cmp $-11, %rax                 /* stat admission reports EAGAIN */
    jne fail

    inc %r12d
    mov $3, %eax                   /* consume the alias */
    mov %r13d, %edi
    syscall
    test %rax, %rax
    jne fail
    mov $3, %eax                   /* final close succeeds after withdrawal */
    mov %ebx, %edi
    syscall
    test %rax, %rax
    jne fail
    mov $3, %eax                   /* descriptor was consumed */
    syscall
    cmp $-9, %rax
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
