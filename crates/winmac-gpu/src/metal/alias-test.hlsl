// One piece of title memory under two GPU addresses (metal/tests.rs, `a_write_through_one_address_is_seen_at_the_other`):
// mode 0 looks at every word and notes what it saw behind them, mode 1 adds one to every word.
RWStructuredBuffer<uint> memory : register(u0);
cbuffer Say : register(b0) { uint mode; };
static const uint WORDS = 1 << 18;
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (mode == 0) memory[WORDS + id.x] = memory[id.x];
    else memory[id.x] += 1;
}
