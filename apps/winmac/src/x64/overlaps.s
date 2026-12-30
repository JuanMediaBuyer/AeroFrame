    .globl winmac_overlap_hook
winmac_overlap_hook:
    lea rcx, [rax + 2*rax]
    lea rsi, [rax + 1]
    lea rcx, [r15 + 8*rcx]
    mov [rbp + 8], rcx
    sub rsp, 0x30
    mov [rsp + 0x28], rdx
    mov rcx, r15
    mov r8, r13
    mov r9, rax
    mov rax, [rbp + 0x18]
    mov [rsp + 0x20], rax
    mov rdx, [rbp + 0x10]
    call {overlaps}
    add rsp, 0x30
    mov edx, eax
    jmp qword ptr [rip + {overlap_resume}]
