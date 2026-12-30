    .globl winmac_counted_sleep
winmac_counted_sleep:
    mov rdx, [rsp]
    jmp {counted_sleep_from}

    .globl winmac_counted_wait_one
winmac_counted_wait_one:
    mov r8, [rsp]
    jmp {wait_one_from}

    .globl winmac_counted_wait_one_ex
winmac_counted_wait_one_ex:
    mov r9, [rsp]
    jmp {wait_one_ex_from}

    // Four arguments in registers: the place goes on the stack as a fifth, in a frame of this routine's own (no unwind
    // data: a stack walk from inside the wait ends here).
    .globl winmac_counted_wait_many
winmac_counted_wait_many:
    sub rsp, 0x38
    mov rax, [rsp + 0x38]
    mov [rsp + 0x20], rax
    call {wait_many_from}
    add rsp, 0x38
    ret

    .globl winmac_counted_sleep_condition
winmac_counted_sleep_condition:
    mov r9, [rsp]
    jmp {sleep_condition_from}
