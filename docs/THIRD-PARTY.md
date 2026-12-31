# Third-party licences

What AeroFrame's release holds, and what setup fetches. Every author named in [NOTICE](../NOTICE) is credited there.

## In the release

The release is source text and an app built from `tools/macos/launcher`. It holds no built engine, no Wine and no library of anyone else's.

| Part | Licence |
|---|---|
| AeroFrame, and the parts of WinMac, HybridMac, Silica, ViceMac, Florida Driving Sim, PengVIn, vodka and others named in NOTICE | GPL-3.0-or-later (PengVIn: GPL-3.0), with the credit terms WinMac's and HybridMac's authors add under section 7 |
| Mesa's opcode table and AMD's addrlib rules (`crates/winmac-shader`, `crates/winmac-formats`) | MIT, notices in the files |
| fast-bcpack's lane loop (`crates/winmac-formats/src/bcpack/burst.rs`) | MIT OR Apache-2.0, notice in the file |
| Patches for Wine (`tools/macos/patches`) | LGPL-2.1-or-later, as Wine |
| AeroFrame's name mark, icon and banner | original, GPL-3.0-or-later |
| The PayPal and Ko-fi marks on the donation buttons (`docs/images/{paypal,ko-fi}.svg`), drawn by [Simple Icons](https://github.com/simple-icons/simple-icons) | the drawings: CC0-1.0. The marks are trademarks of PayPal and Ko-fi, shown only to name the service a button opens; neither endorses AeroFrame |

## Fetched or built on your Mac, not in the release

| Part | From | Licence |
|---|---|---|
| Constant tables of Microsoft's BCPack texture format, 78 KB | WinMac's public repository, one commit, checked by SHA-256 (`tools/macos/fetch-bcpack-tables.sh`) | none stated. They are therefore only downloaded, by you, and never passed on |
| Wine, in CodeWeavers' CrossOver sources | media.codeweavers.com | LGPL-2.1-or-later and the licences inside |
| GMP, Nettle, GnuTLS, FreeType, SDL2 | their projects' own servers | LGPL-3.0-or-later or GPL-2.0-or-later (GMP, Nettle), LGPL-2.1-or-later (GnuTLS), FreeType License, Zlib (SDL2) |
| D3DMetal and the Metal shader converter | Apple's Game Porting Toolkit, which you download | Apple's own licence. It may not be passed on, and is not |
| FSR 4 for Metal, crossover-v4.7 | github.com/UzenUPoZiTiV4ik/fsr4-native-macos | its author states no licence for the port as a whole; it holds AMD's FidelityFX code and model. It is therefore only downloaded, by you, and never passed on |
| `amd_fidelityfx_framegeneration_vk.dll` of FidelityFX SDK 2.4.0 | AMD's own repository | MIT. Read as data, never run |
| SPIRV-Cross | Khronos | Apache-2.0 |
| Native ARM64 Wine, its loader, llvm-mingw, FEX (optional) | their projects; see `tools/macos/setup-arm64.sh` | LGPL-2.1-or-later, Apache-2.0 WITH LLVM-exception, MIT |

## Rust packages

Fetched from crates.io in the versions `Cargo.lock` fixes, and built on your Mac.

| Licence | Packages |
|---|---|
| (MIT OR Apache-2.0) AND Unicode-3.0 | unicode-ident 1.0.27 |
| 0BSD OR MIT OR Apache-2.0 | adler2 2.0.1 |
| Apache-2.0 OR MIT | equivalent 1.0.3, fastrand 2.5.0, indexmap 2.14.2, object 0.41.0, pin-project-lite 0.2.18, utf8parse 0.2.2 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | rustix 1.1.6 |
| BSD-3-Clause | opus-pure 0.2.4 |
| CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | blake3 1.8.7 |
| CC0-1.0 OR MIT-0 OR Apache-2.0 | constant_time_eq 0.4.2 |
| MIT | block2 0.6.2, iced-x86 1.22.0, libmimalloc-sys 0.1.49, matchers 0.2.0, mimalloc 0.1.52, nu-ansi-term 0.50.3, objc2 0.6.5, objc2-encode 4.1.0, objc2-foundation 0.3.2, sharded-slab 0.1.7, strsim 0.11.1, tracing 0.1.44, tracing-attributes 0.1.31, tracing-core 0.1.36, tracing-log 0.2.0, tracing-subscriber 0.3.23, winnow 1.0.5 |
| MIT OR Apache-2.0 | anstream 1.0.0, anstyle 1.0.14, anstyle-parse 1.0.0, anstyle-query 1.1.5, anstyle-wincon 3.0.11, anyhow 1.0.104, arrayvec 0.7.8, bitflags 2.13.2, cc 1.11.3, cfg-if 1.0.5, clap 4.6.9, clap_builder 4.6.7, clap_derive 4.6.9, clap_lex 1.1.2, colorchoice 1.0.5, cpufeatures 0.3.1, crossbeam-deque 0.8.8, crossbeam-epoch 0.9.21, crossbeam-utils 0.8.23, either 1.19.0, errno 0.3.15, fast-bcpack 0.2.0, find-msvc-tools 0.1.15, getrandom 0.4.3, hashbrown 0.17.2, heck 0.5.0, is_terminal_polyfill 1.70.2, lazy_static 1.5.1, libc 0.2.191, log 0.4.35, once_cell 1.21.4, once_cell_polyfill 1.70.2, proc-macro2 1.0.107, quote 1.0.47, rayon 1.12.0, rayon-core 1.13.0, regex-automata 0.4.19, regex-syntax 0.8.12, serde 1.0.229, serde_core 1.0.229, serde_derive 1.0.229, serde_spanned 1.1.3, shlex 2.0.1, smallvec 1.16.6, syn 2.0.119, syn 3.0.10, tempfile 3.27.0, thiserror 2.0.21, thiserror-impl 2.0.21, thread_local 1.1.10, toml 1.2.2+spec-1.1.0, toml_datetime 1.1.3+spec-1.1.0, toml_parser 1.1.6+spec-1.1.0, toml_writer 1.2.0+spec-1.1.0, windows 0.62.2, windows-collections 0.3.2, windows-core 0.62.2, windows-future 0.3.2, windows-implement 0.60.2, windows-interface 0.59.3, windows-link 0.2.1, windows-numerics 0.3.1, windows-result 0.4.1, windows-strings 0.5.1, windows-sys 0.61.2, windows-threading 0.2.1 |
| MIT OR Zlib OR Apache-2.0 | miniz_oxide 0.9.1 |
| Unlicense OR MIT | aho-corasick 1.1.5, memchr 2.8.3, winapi-util 0.1.11 |
| Unlicense OR MIT | same-file 1.0.6, walkdir 2.5.1 |
| Zlib | zlib-rs 0.6.9 |
| Zlib OR Apache-2.0 OR MIT | dispatch2 0.3.1, objc2-core-foundation 0.3.2, objc2-metal 0.3.2 |
| Not used in a Mac build (named in the lock file only) | linux-raw-sys 0.12.1, r-efi 6.0.0, valuable 0.1.1 |
