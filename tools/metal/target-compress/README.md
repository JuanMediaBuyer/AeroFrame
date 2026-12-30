# Render targets without pixel-format views

Every texture is made with `MTLTextureUsagePixelFormatView`, and an M5 (Apple family 10) compresses none made so. A
switch that left the flag out for RGBA16F and RG16F targets (`WINMAC_METAL_TARGET_COMPRESS`, never on) was taken out
again on 20 December 2026:

- **It is worth little here.** `run.sh` on a 10-core M5, microseconds a use at 864x480: RGBA16F read in order 4 less at
  best, RG16F, RG11B10F and RGBA8 nothing. Reads far apart take longer from a compressed target (RG16F 2.6 ms against
  0.8). At 1920x1080, past the GPU's caches, RGBA16F read in order takes 91 against 249; the title has two such targets
  at that size. All of it is a few tenths of a millisecond of a 38 ms frame, by estimate.
- **It cannot be made safe.** Textures are found by address, size and texel size, so a resource of another format can
  ask for a view of one made without the flag. Metal does not allow that view, and an M5 reads wrong texels through it
  where the channels differ. The texture cannot be made again in its place: lists that name the old one are recorded on
  several threads and not submitted yet, and heap slots name it, so there is no point at which its contents could be
  copied over in order. What is left is an undeclared view, an empty slot or lost contents.

The title does view targets of other typed formats otherwise (RGBA8 as sRGB, R32_UINT as RGB9E5), so a typed format
says nothing by itself. `WINMAC_METAL_VIEW_CENSUS=1` logs which are. The textures the bridge makes for itself have no
such flag.
