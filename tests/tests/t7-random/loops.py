#!/usr/bin/env python3
"""Random loops over bytes (run.py --loops).

    loops.py SEED

loomcc keeps byte counters in 16-bit registers and masks them only where a
range analysis (crates/opt/src/bytes.rs) cannot show that a step stays under
256. gen.py's loops count a few steps upwards; these start, step, compare and
leave in every way, wrap round, change their counters in the body, and use them
as indexes. Each function has a budget of iterations, so all of them end.

The program folds the results and the arrays into a checksum, printed when
LOOMCC_T7_PRINT is defined, else compared with EXPECTED (as gen.py's).
"""
import random
import sys


def generate(seed):
    R=random.Random(seed); fs=[]
    K=lambda: R.choice([0,1,2,3,5,8,16,31,63,64,100,127,128,129,200,250,253,254,255,R.randrange(256)])
    for n in range(10):
        vs=['i','j','k']
        def e(d=0):
            c=R.randrange(9 if d<2 else 3)
            v=R.choice(vs)
            if c==0: return str(K())
            if c in(1,2): return v
            if c==3: return f"a[{v}]"
            if c==4: return f"a[(u8)({v}{R.choice('+-')}{K()})]"
            if c==5: return f"(u8)w[{v}]"
            if c==6: return f"(u8)({e(d+1)}{R.choice('+-&|^')}{e(d+1)})"
            if c==7: return f"(u8)({v}>>{R.randrange(8)})"
            return f"(u8)({v}<{e(d+1)})"
        def step(v):
            c=R.randrange(8)
            if c<3: return v+R.choice(['++','--'])
            if c<6: return f"{v}{R.choice(['+=','-='])}{R.choice([1,2,3,4,8,16,K()])}"
            if c==6: return f"{v}=(u8)({v}{R.choice('+-')}{K()})"
            return f"{v}={e()}"
        def cond(v):
            o=R.choice(['<','<=','>','>=','!=','==','<','!='])
            return R.choice([f"{v}{o}{K()}",f"{v}{o}{K()}",f"{v}{o}{e()}",f"{v}{o}p",f"{K()}{o}{v}",v,f"(s8){v}{o}(s8){K()}"])
        def stmt(d,lv):
            c=R.randrange(11)
            v=R.choice(vs)
            if c==0: return f"a[{v}]={e()};"
            if c==1: return f"w[{v}]=(u16)(w[{R.choice(vs)}]+{v});"
            if c==2: return f"s=(u16)(s+w[{v}]);"
            if c==3: return f"s=(u16)((s<<1)^{e()});"
            if c==4: return f"r=(u8)(r{R.choice('+-^|&')}{e()});"
            if c==5: return f"if({cond(v)}){{{stmt(d+1,lv)}{R.choice(['','break;' if lv else '','continue;' if lv else ''])}}}"
            if c==6: return step(v)+';'
            if c==7: return f"t={v}; s=(u16)(s+t);"
            if d<2: return loop(d+1)
            return f"a[{v}]++;"
        def loop(d):
            v=R.choice(vs); body=''.join(stmt(d,True) for _ in range(R.randrange(1,4))); g="if(!--fuel)return (u16)(s^r);"
            k=R.randrange(4)
            init=R.choice([f"{v}={K()};",f"{v}={K()};",f"{v}=p;",""])
            if k<2: return f"{init}for(;{cond(v)};{step(v)}){{{g}{body}}}"
            if k==2: return f"{init}do{{{g}{body}{step(v)};}}while({cond(v)});"
            return f"{init}while({R.choice([v+'--',v+'++','--'+v,'++'+v,cond(v)])}){{{g}{body}{step(v) if R.random()<.5 else ''};}}"
        body=''.join(loop(0) for _ in range(R.randrange(1,3)))
        fs.append(f"u16 f{n}(u8 p,u8 k){{u8 i={K()},j={K()},r=0;u16 s=0,t=0;u16 fuel=300;{body}return (u16)(s^i^(j<<8)^k^r^t);}}")
    m="static u16 checksum(void){u16 h=0,n;for(n=0;n<256;n++){a[n]=(u8)(n*37+11);w[n]=(u16)(n*257);}"
    for n in range(10):
        for _ in range(2): m+=f"h=(u16)(h*31u+f{n}({K()},{K()}));"
    m+="for(n=0;n<256;n++)h=(u16)(h*31u+(u16)(a[n]^w[n]));"
    return f"""typedef unsigned char u8;
typedef signed char s8;
typedef unsigned short u16;
u8 a[256];
u16 w[256];
{chr(10).join(fs)}
{m}return h;}}
#ifdef LOOMCC_T7_PRINT
int printf(const char *, ...);
int main(void) {{ printf("%u\\n", (unsigned)checksum()); return 0; }}
#else
int main(void) {{ return checksum() != EXPECTED; }}
#endif
"""


if __name__ == "__main__":
    sys.stdout.write(generate(int(sys.argv[1])))
