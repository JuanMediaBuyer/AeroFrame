    // winmac_overlap_test(entries, lists, n, i, out, count): enters the hook in a frame like the title's; the answer is
    // the new count, or -1 if a register that the code behind the loop reads was changed.
    .globl winmac_overlap_test
winmac_overlap_test:
    push rbx
    push rbp
    push rsi
    push rdi
    push r12
    push r13
    push r14
    push r15
    sub rsp, 0x48
    lea rbp, [rsp + 0x20]
    mov [rbp + 0x10], rdx
    mov rax, [rsp + 0xB0]
    mov [rbp + 0x18], rax
    mov edx, [rsp + 0xB8]
    mov r15, rcx
    mov r13, r8
    mov rax, r9
    mov rbx, r9
    mov r12, rsp
    lea rdi, [rip + 2f]
    lea r14, [rip + {overlap_resume}]
    mov [r14], rdi
    jmp winmac_overlap_hook
2:
    mov eax, edx
    lea rcx, [rbx + 1]
    cmp rsi, rcx
    jne 3f
    cmp rsp, r12
    je 4f
3:
    mov eax, -1
4:
    add rsp, 0x48
    pop r15
    pop r14
    pop r13
    pop r12
    pop rdi
    pop rsi
    pop rbp
    pop rbx
    ret
