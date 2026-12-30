# What a translation costs on this Mac's GPU

    export MSC_LIB=<wine-cx>/lib/external/D3DMetal.framework/Versions/A/Resources/libmetalirconverter.dylib
    xcrun clang -arch x86_64 -fobjc-arc -O2 -w -framework Metal -framework Foundation stats.m -o /tmp/stats
    xcrun clang -arch x86_64 -fobjc-arc -O2 -w -framework Metal -framework Foundation time.m -o /tmp/time

1. Programs: link the shader cache's containers (`cache/shader-containers/*/*.bin`) as `<first 16 of the name>.cdxil`
   in a folder outside the repository.
2. Translations: `CAPTURE_SCAN_DIR=<that> CAPTURE_SCAN_OUT=<folder outside> cargo test --release -p winmac-shader --lib
   write_translations -- --ignored` writes each with every switch listed there.
3. `stats` on the lists of two kinds, and compare. **Fewer instructions are not less time**: an M5 runs integer and
   float instructions beside each other, so `time` decides (the legacy multiply's shorter test has half the integer
   instructions and takes 5 % longer).

`forms/run.py [constants|multiply]` times forms of one calculation against each other in a small Metal program, with the
compiler's counts, in turns; nothing else may use the GPU meanwhile. `forms/forms.m` takes any other set as a JSON file.
