#!/usr/bin/env python3
"""Forms of one calculation, timed on this GPU: python3 tools/metal/shader-stats/forms/run.py [constants|multiply]

constants: how the game's constant buffers are read, and whether the compiler reads them once a dispatch or once a thread.
multiply:  the console's product (0 times anything is +0), as the translator writes it and otherwise, in a chain and at the
           density of the busiest programs.
"""
import json, os, subprocess, sys, tempfile

OUT = "texture2d<float,access::write>o[[texture(0)]],uint2 p[[thread_position_in_grid]])"


def constants():
    head, point = "kernel void k(constant R&r[[buffer(2)]]," + OUT + "{", "float4 x=float4(float2(p),0,1);"
    direct = "kernel void k(constant R&r[[buffer(2)]],constant float4*c[[buffer(4)]]," + OUT + "{"
    entry = "device const float4*b=(device const float4*)r.heap[r.idx].va;uint n=uint(r.heap[r.idx].meta);"
    rows = lambda f: "".join(f"x=fma(x,{f(i)},float4(.7f));" for i in range(16))
    side, end = lambda s: "if((p.x^p.y)&8){" + s + "}", "o.write(x,p);}"
    checked = lambda i: f"({i * 16 + 16}u<=n?b[{i}]:float4(0))"
    return {
        "a buffer bound, 16 rows": direct + point + rows(lambda i: f"c[{i}]") + end,
        "b address in the arguments": head + point + rows(lambda i: f"r.cb[{i}]") + end,
        "c the same in a branch": head + point + side(rows(lambda i: f"r.cb[{i}]")) + end,
        "d address from a descriptor": head + entry + point + rows(lambda i: f"b[{i}]") + end,
        "e the same in a branch": head + entry + point + side(rows(lambda i: f"b[{i}]")) + end,
        "f from a descriptor, bounds checked": head + entry + point + rows(checked) + end,
        "g the same in a branch": head + entry + point + side(rows(checked)) + end,
    }


def multiply():
    head = "kernel void k(constant R&r[[buffer(2)]],device const float4*in[[buffer(3)]]," + OUT
    head += "{float4 a=in[p.x&255],b=in[(p.y&255)+256];float4 x=a,y=b;"
    forms = {
        "0 plain product": "return a*b;",
        "1 as the translator writes it": "float m=a*b;bool z=((u(a)&0x7f800000u)==0u)|((u(b)&0x7f800000u)==0u);return select(m,0.0f,z);",
        "2 two float compares": "return select(a*b,0.0f,(a==0.0f)|(b==0.0f));",
        "3 the lesser magnitude": "return select(a*b,0.0f,fmin(fabs(a),fabs(b))==0.0f);",
        "4 one factor made safe": "float c=select(b,0.0f,a==0.0f);return select(fma(a,c,0.0f),0.0f,b==0.0f);",
    }

    def body(rest):
        s = ""
        for _ in range(6):
            s += "x=float4(L(x.x,y.y),L(x.y,y.z),L(x.z,y.w),L(x.w,y.x))+a;"
            for j in range(rest):
                s += "y=select(y,x,as_type<uint4>(x)>as_type<uint4>(y));" if j % 5 == 4 else "y=fma(y.yzwx,x,b);" if j % 2 else "x=fma(x.wxyz,y,a);"
            s += "y=float4(L(y.x,x.y),L(y.y,x.z),L(y.z,x.w),L(y.w,x.x))+b;"
        return s

    return {f"{where} {name}": "inline uint u(float x){return as_type<uint>(x);}inline float L(float a,float b){" + f + "}" + head + body(rest) + "o.write(x+y,p);}"
            for where, rest in (("chain:", 0), ("mixed:", 10)) for name, f in forms.items()}


if __name__ == "__main__":
    sets = {"constants": constants, "multiply": multiply}
    names = sys.argv[1:] or list(sets)
    if any(n not in sets for n in names):
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as work:
        here = os.path.dirname(os.path.abspath(__file__))
        subprocess.run(["clang", "-fobjc-arc", "-O2", here + "/forms.m", "-framework", "Metal", "-framework", "Foundation", "-framework", "QuartzCore",
                        "-framework", "CoreGraphics", "-o", work + "/forms"], check=True)
        for n in names:
            print(n, flush=True)
            json.dump(sets[n](), open(work + "/f.json", "w"))
            subprocess.run([work + "/forms", work + "/f.json"], check=True)
