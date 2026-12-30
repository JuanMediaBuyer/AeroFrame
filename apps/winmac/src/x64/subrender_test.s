    // winmac_track_test(record, slot, value, seen: *mut [u64; 4]): both kinds of pointer of a slot stored, read back and
    // cleared as the title's code does it, with every other register and the flags as they were at each step. What was
    // read back before and after the clearing is left in `seen`; the answer is 0, or the number of the step that
    // changed something.
    .globl winmac_track_test
winmac_track_test:
    push rbx
    push rbp
    push rsi
    push rdi
    push r12
    push r13
    push r14
    push r15
    sub rsp, 0x68
    movups [rsp + 0x20], xmm6
    mov r13, rcx
    mov r14, rcx
    mov edi, edx
    mov r15, r8
    mov rbp, r9
    pcmpeqd xmm0, xmm0
    movaps xmm5, xmm0
    movaps xmm6, xmm0
    mov rax, 0x1111
    mov rcx, 0x2222
    mov rdx, 0x3333
    mov rsi, 0x4444
    mov r8, 0x5555
    mov r9, 0x6666
    mov r10, 0x7777
    mov r11, 0x8888
    mov r12, r15
    call winmac_track_store_first
    mov dword ptr [rsp + 0x40], 1
    call 9f
    xor r12d, r12d
    call winmac_track_load_first
    mov dword ptr [rsp + 0x40], 2
    call 9f
    mov [rbp], r12
    lea rbx, [r15 + 1]
    mov r12d, edi
    call winmac_track_store_second
    mov dword ptr [rsp + 0x40], 3
    call 9f
    xor ebx, ebx
    call winmac_track_load_second
    mov dword ptr [rsp + 0x40], 4
    call 9f
    mov [rbp + 8], rbx
    // The two that clear keep the flags: carry and zero set before, and still set after.
    cmp eax, eax
    stc
    call winmac_track_clear_first
    mov dword ptr [rsp + 0x40], 5
    jnc 8f
    jnz 8f
    call 9f
    cmp eax, eax
    stc
    call winmac_track_clear_second
    mov dword ptr [rsp + 0x40], 6
    jnc 8f
    jnz 8f
    call 9f
    call winmac_track_load_second
    mov [rbp + 24], rbx
    call winmac_track_load_first
    mov [rbp + 16], r12
    xor eax, eax
    jmp 7f
8:
    mov eax, [rsp + 0x40]
7:
    movups xmm6, [rsp + 0x20]
    add rsp, 0x68
    pop r15
    pop r14
    pop r13
    pop r12
    pop rdi
    pop rsi
    pop rbp
    pop rbx
    ret
9:
    cmp rax, 0x1111
    jne 6f
    cmp rcx, 0x2222
    jne 6f
    cmp rdx, 0x3333
    jne 6f
    cmp rsi, 0x4444
    jne 6f
    cmp r8, 0x5555
    jne 6f
    cmp r9, 0x6666
    jne 6f
    cmp r10, 0x7777
    jne 6f
    cmp r11, 0x8888
    jne 6f
    movmskps eax, xmm0
    cmp eax, 15
    jne 6f
    movmskps eax, xmm5
    cmp eax, 15
    jne 6f
    movmskps eax, xmm6
    cmp eax, 15
    jne 6f
    mov eax, 0x1111
    ret
6:
    add rsp, 8
    jmp 8b

    // winmac_shadow_view_test(row, scaled, index, seen: *mut [usize; 2]): the two routines that read a view.
    .globl winmac_shadow_view_test
winmac_shadow_view_test:
    push r12
    push r15
    sub rsp, 0x28
    mov r10, r9
    mov r11, rcx
    mov eax, edx
    mov rdx, rcx
    mov rcx, r8
    mov r8d, eax
    call winmac_shadow_view_r12
    mov [r10], r12
    mov eax, r8d
    call winmac_shadow_view_r15
    mov [r10 + 8], r15
    xor eax, eax
    cmp rdx, r11
    setne al
    add rsp, 0x28
    pop r15
    pop r12
    ret
