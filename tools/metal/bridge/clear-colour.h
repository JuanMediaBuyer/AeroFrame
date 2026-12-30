// A load action's clear colour for a target of whole numbers, held to what the format holds, NaN as 0, as D3D clears it.
// Metal turns the double into a whole number on the processor: natively that saturates, under Rosetta what is out of range
// becomes 0 (R32_UINT cleared to +inf, "nothing in front", came out as 0; M5, macOS 27.0.1, 30 December 2026). The compute
// clear of WINMAC_METAL_INT_CLEARS sees to targets that shaders can write; those WINMAC_METAL_RT_COMPRESS leaves without
// that use come here. Other formats take the colour as it is: Metal's answer is D3D's there, under Rosetta too.
static BOOL clear_range(MTLPixelFormat f, double lo[4], double hi[4])
{
    double bits;
    BOOL sign = NO;
    switch (f) {
    case MTLPixelFormatR8Sint: case MTLPixelFormatRG8Sint: case MTLPixelFormatRGBA8Sint: sign = YES; // fall through
    case MTLPixelFormatR8Uint: case MTLPixelFormatRG8Uint: case MTLPixelFormatRGBA8Uint: bits = 8; break;
    case MTLPixelFormatR16Sint: case MTLPixelFormatRG16Sint: case MTLPixelFormatRGBA16Sint: sign = YES; // fall through
    case MTLPixelFormatR16Uint: case MTLPixelFormatRG16Uint: case MTLPixelFormatRGBA16Uint: bits = 16; break;
    case MTLPixelFormatR32Sint: case MTLPixelFormatRG32Sint: case MTLPixelFormatRGBA32Sint: sign = YES; // fall through
    case MTLPixelFormatR32Uint: case MTLPixelFormatRG32Uint: case MTLPixelFormatRGBA32Uint: bits = 32; break;
    case MTLPixelFormatRGB10A2Uint: bits = 10; break;
    default: return NO;
    }
    for (int i = 0; i < 4; i++) {
        double b = f == MTLPixelFormatRGB10A2Uint && i == 3 ? 2 : bits;
        lo[i] = sign ? -ldexp(1, (int)b - 1) : 0;
        hi[i] = ldexp(1, (int)b - (sign ? 1 : 0)) - 1;
    }
    return YES;
}
static MTLClearColor clear_colour(id<MTLTexture> t, double r, double g, double b, double a)
{
    double v[4] = { r, g, b, a }, lo[4], hi[4];
    if (clear_range(t.pixelFormat, lo, hi))
        for (int i = 0; i < 4; i++) v[i] = v[i] != v[i] ? 0 : v[i] < lo[i] ? lo[i] : v[i] > hi[i] ? hi[i] : v[i];
    return MTLClearColorMake(v[0], v[1], v[2], v[3]);
}
