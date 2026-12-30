    .globl winmac_title_sleep
winmac_title_sleep:
    mov rdx, [rsp]
    jmp {sleep_from}
