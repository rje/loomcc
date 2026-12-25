#!/usr/bin/env python3
"""Random pointers (run.py --pointers).

    pointers.py SEED

loomcc finds, over the whole program, which pointers can only point at
variables, which are all in one bank, and gives those 16 bits
(crates/opt/src/near.rs). These programs hand pointers to variables, to
constants and to nothing through parameters, results, static variables,
fields, tables of functions and other pointers, in every mixture.

A pointer to a structure always points at one of the elements 2 to 5 of an
array of eight, and is only followed by up to two elements either way. Of the
names, `a b c` are never null and `x y z` may be. All arithmetic is cut to 16
bits, so that the program means the same where int has 32: the checksum comes
from the host's own compiler.
"""
import random
import sys


def generate(seed):
    R = random.Random(seed)
    # How much of the program deals in constants and in memory.
    rom, mem = R.choice([0, .1, .5]), R.choice([0, .1, .4])
    fs, protos = [], []
    small = lambda: R.choice(["0", "1", "2", "3", "7", "u8at", "one", "zero"])

    def body(n):
        """One function: (text, result type, may the result be null?)"""
        out = []
        # name -> (may point to constants, may be null)
        vs = {v: (False, v in "xyz") for v in "abxy"}
        vs |= {v: (True, v in "xyz") for v in "cz"}
        ks = ["k", "m"]

        def num(d=0):
            c = R.randrange(9 if d < 2 else 3)
            if c == 0: return str(R.randrange(300))
            if c == 1: return R.choice(ks)
            if c == 2: return "(u16)i"
            if c < 6: return field(d)
            if c == 6: return f"(u16)({num(d + 1)}{R.choice('+-^&|')}{num(d + 1)})"
            if c == 7:
                p, q = R.choice(list(vs)), R.choice(list(vs))
                return f"(u16)({p}{R.choice(['==', '!='])}{q})"
            return f"(u16)w[{R.randrange(3)}]"

        def field(d=0):
            p = R.choice(list(vs))
            at = R.choice(["->k", "->k", "->t", "->b[i&1]", "->s", "[1].k", "[-1].t", "[-2].s", "[i&1].b[1]", "[2].k"])
            return f"(u16)({p}?{p}{at}:9)" if vs[p][1] else f"(u16){p}{at}"

        def ptr(const, null, d=0):
            """An expression for a pointer that a variable of this kind may hold."""
            c = R.randrange(12)
            if null and c < 2: return "0"
            if const and R.random() < rom: return f"&C[2+({num(2)}&3)]"
            if R.random() < mem:
                p = R.choice([v for v in "ab" + ("c" if const else "")])
                return f"{p}->to" if null else f"({p}->to?{p}->to:&N[3])"
            if c < 6:
                same = [v for v, (k, z) in vs.items() if (const or not k) and (null or not z)]
                if same: return R.choice(same)
            if c < 8:
                g = R.choice(["gs", "gn"] if null else ["gs"])
                if const and R.random() < .5: g = "gc"
                return g
            if c < 10 and d == 0:
                can = [f for f in protos if (const or not f[1]) and (null or not f[2])]
                if can: return call(R.choice(can))
            return f"&{R.choice('NM')}[2+({num(2)}&3)]"

        def call(f):
            args = [ptr(k, z, 1) for k, z in f[3]]
            return f"{f[0]}({','.join(args + [num(2)])})"

        def stmt(d):
            c = R.randrange(15)
            v = R.choice(list(vs))
            k, z = vs[v]
            if c < 3: return f"{v}={ptr(k, z)};"
            if c < 5:
                p = R.choice("abxy")
                at = R.choice(["->k", "->t", "->s", "[1].s", "[-1].k", "->b[2]", "[-2].t"])
                ty = "u8" if at[-1] in "t]" else "u16"
                op = R.choice(["=", "=", "+=", "^="])
                g = f"if({p})" if p in "xy" else ""
                s = f"{p}{at}{op}({ty}){num()};" if R.random() < .7 else f"{p}{at}{R.choice(['++', '--'])};"
                return g + s
            if c == 5: return f"{R.choice(ks)}={num()};"
            if c == 6: return f"m=(u16)(m*3u+{num()});"
            if c == 7 and protos: return f"m^=(u16)({call(R.choice(protos))}!=0);"
            if c == 8: return R.choice([f"gs={ptr(False, False)};", f"gn={ptr(False, True)};", f"gc={ptr(True, False)};"])
            if c == 9: return f"{R.choice('ab')}->to={ptr(False, True)};"
            if c == 10: return f"if({R.choice([v, '!' + v, num() + '>' + num()])}){{{stmt(d + 1)}}}else{{{stmt(d + 1)}}}"
            if c == 11 and d < 2: return f"for(i=0;i<{R.randrange(1, 5)};i++){{{stmt(9)}{stmt(9)}}}"
            if c == 12: return f"*w=(u16)(*w+{num()});" + R.choice(["", "w=&V[2+(k&3)];", f"w=&{R.choice('abc')[0:1].replace('c', 'a')}->s;"])
            if c == 13: return R.choice([f"*{R.choice('ab')}=*{R.choice('abc')};", "swap(&a,&b);", "swap(&x,&y);",
                                         f"T[{R.randrange(3)}]({ptr(False, False, 1)});", f"if({v})m+=U[k&1]({v});"])
            # Along the array, between two places in it.
            p = R.choice("ab")
            return f"for({p}=&{R.choice('NM')}[2],i=0;i<3;i++){{{p}++;m+={field()};}}"

        nargs = R.randrange(1, 4)
        kinds = [(R.random() < .4, R.random() < .5) for _ in range(nargs)]
        ps = [f"p{q}" for q in range(nargs)]
        params = ",".join(f"{'const ' if k else ''}struct n*{p}" for (k, _), p in zip(kinds, ps))
        ret = R.choice(["u16", "ptr", "ptr"])
        rk, rz = R.random() < .4, R.random() < .5
        for v, (k, z) in vs.items():
            same = [p for p, (pk, pz) in zip(ps, kinds) if (k or not pk) and (z or not pz)]
            first = R.choice(same) if same and R.random() < .7 else "0" if z and R.random() < .3 else f"&{R.choice('NM')}[{R.randrange(2, 6)}]"
            out.append(f"{'const ' if k else ''}struct n*{v}={first};")
        out.append(f"u16 m=1,*w=&V[{R.randrange(2, 6)}];u8 i=0;")
        out += [stmt(0) for _ in range(R.randrange(3, 9))]
        if ret == "u16":
            out.append(f"return (u16)(m^k^{field()}^*w);")
            return f"static u16 f{n}({params},u16 k){{" + "\n  ".join(out) + "}", (f"f{n}", True, True, kinds, True)
        out.append(f"V[1]^=m;*w^=k;return {ptr(rk, rz, 1)};")
        return f"static {'const ' if rk else ''}struct n*f{n}({params},u16 k){{" + "\n  ".join(out) + "}", (f"f{n}", rk, rz, kinds, False)

    calls = []
    for n in range(7):
        text, sig = body(n)
        fs.append(text)
        if not sig[4]: protos.append(sig)
        calls.append(sig)
    m = ""
    for n, (f, k, z, kinds, plain) in enumerate(calls):
        for _ in range(2):
            args = [R.choice(["0"] if kz and R.random() < .3 else ["&C[3]"] if kk and R.random() < rom else ["&N[4]", "&M[2]", "gs"]) for kk, kz in kinds]
            c = f"{f}({','.join(args)},{R.randrange(500)})"
            m += f"  h=(u16)(h*31u+{c});\n" if plain else f"  {{const struct n*r={c};h=(u16)(h*31u+(r?r->k+r->t:5));}}\n"
    nums = lambda: ",".join(f"{{{R.randrange(999)},0,{R.randrange(256)},{{1,2,{R.randrange(256)}}},{R.randrange(999)}}}" for _ in range(8))
    nl = "\n"
    return f"""typedef unsigned char u8;
typedef unsigned short u16;
struct n {{ u16 k; struct n *to; u8 t, b[3]; u16 s; }};
struct n N[8], M[8];
const struct n C[8] = {{{nums()}}};
u16 V[8];
static struct n *gs, *gn;
static const struct n *gc;
static void swap(struct n **p, struct n **q) {{ struct n *t = *p; *p = *q; *q = t; }}
static void t0(struct n *p) {{ u8 i; for (i = 0; i < 3; i++) p->b[i] += p->t; p->s++; }}
static void t1(struct n *p) {{ u8 i; for (i = 0; i < 3; i++) p[1].b[i] ^= p[-1].b[i]; p->k--; }}
static void t2(struct n *p) {{ if (p->to) p->to->k ^= p->k; gn = p; }}
static u16 u0(const struct n *p) {{ return (u16)(p->k + p->b[1]); }}
static u16 u1(const struct n *p) {{ return (u16)(p[1].s ^ p->t); }}
static void (*const T[3])(struct n *) = {{t0, t1, t2}};
static u16 (*U[2])(const struct n *) = {{u0, u1}};
{nl.join(fs)}
static u16 checksum(void)
{{
  u16 h = 0; u8 i;
  for (i = 0; i < 8; i++) {{
    N[i].k = i * 5; N[i].t = i; N[i].s = i + 90; N[i].b[1] = i * 3; N[i].to = i & 1 ? &M[2 + (i >> 1)] : 0;
    M[i].k = i * 7; M[i].t = 9 - i; M[i].s = i ^ 85; M[i].b[2] = i; M[i].to = i & 2 ? &N[5 - (i >> 1)] : 0;
    V[i] = i * 1000;
  }}
  gs = &N[3]; gc = &{R.choice(["C", "M"]) if rom else "M"}[4];
{m}  for (i = 0; i < 8; i++) {{
    h = (u16)(h * 31u + (N[i].k ^ N[i].s) + N[i].t + N[i].b[0] + N[i].b[1] + N[i].b[2]);
    h = (u16)(h * 31u + (M[i].k ^ M[i].s) + M[i].t + M[i].b[0] + M[i].b[1] + M[i].b[2]);
    h = (u16)(h * 31u + V[i] + (N[i].to ? N[i].to->k : 1) + (M[i].to ? M[i].to->k : 2));
  }}
  return (u16)(h ^ (gn ? gn->k : 3) ^ gs->s ^ gc->k);
}}
#ifdef LOOMCC_T7_PRINT
int printf(const char *, ...);
int main(void) {{ printf("%u\\n", (unsigned)checksum()); return 0; }}
#else
int main(void) {{ return checksum() != EXPECTED; }}
#endif
"""


if __name__ == "__main__":
    sys.stdout.write(generate(int(sys.argv[1])))
