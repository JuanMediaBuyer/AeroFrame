/* What tools/macos/arm64ec-lld-link.sh adds to llvm-mingw's C startup code for a Rust program: the empty lists of
 * constructors that lld makes by itself only in its MinGW mode, and the table a C++ `type_info` points to, which
 * Rust's panics name in their type descriptor (Microsoft has it in the static part of its runtime; nothing calls
 * through it). */
__asm__(".section .rdata,\"dr\"\n.balign 16\n"
        ".globl __CTOR_LIST__\n__CTOR_LIST__:\n.quad -1\n.quad 0\n"
        ".globl __DTOR_LIST__\n__DTOR_LIST__:\n.quad -1\n.quad 0\n"
        ".globl \"??_7type_info@@6B@\"\n\"??_7type_info@@6B@\":\n.quad 0\n.quad 0\n");
