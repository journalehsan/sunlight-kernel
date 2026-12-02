.section .rodata
path: .asciz "/mnt/mapdata"
.text
.globl _start
_start:
    mov $40, %eax
    lea path(%rip), %rdi
    mov $2, %esi
    xor %edx, %edx
    syscall
    test %rax, %rax
    js failed
    mov %rax, %rsi
    mov $1, %edx
    mov $9, %edi
    mov $0xf1cf, %eax
    syscall
    cmp $-1, %rax
    jne failed
    mov $10, %edi
    mov $0xf1cf, %eax
    syscall
    cmp $-1, %rax
    jne failed
    xor %edi, %edi
    jmp done
failed:
    mov $1, %edi
done:
    mov $20, %eax
    syscall
    ud2
