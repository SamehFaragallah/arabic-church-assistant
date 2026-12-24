"""What the program is made of: the linker map of an MSVC build, summed by crate.

Make the map with the final link only (nothing else is rebuilt):
  cargo rustc --profile ship -p aca-app --bin arabic-church-assistant --target-dir target/rel -- -C link-arg=/MAP:<file>
then:
  python tools/exe_parts.py <file> [--top 40] [--crate <name>] [--unwind] [--grep <regex>] [--versions <crate>]   (--unwind: the cleanups run while a panic
  unwinds, and their tables, on a line of their own instead of in their crates)

Each symbol's size is the distance to the next symbol in its section. A generic function of core/alloc/std (drop
glue, Vec, Option, iterators, ...) counts for the crate of the types it was made for, when the name says so. Data
with no name (string and table constants) cannot be put to a crate: it is shown as one line per section.
"""
import re
import sys
from collections import defaultdict

STD = {"core", "alloc", "std", "compiler_builtins", "hashbrown", "std_detect", "panic_unwind", "rustc_demangle", "memchr", "adler2", "miniz_oxide", "addr2line", "gimli", "object", "unwind"}


def v0_crates(sym):
    """crate names mentioned in a v0-mangled symbol (_R...), in order"""
    out, i = [], 0
    while True:
        m = re.compile(r"C(?:s[0-9a-zA-Z]*_)?(\d+)").search(sym, i)
        if not m:
            return out
        n, j = int(m.group(1)), m.end()
        name = sym[j:j + n]
        if name.startswith("_"):
            name = name[1:]
        if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name):
            out.append(name)
        i = j + n if n else m.end()


def legacy_crates(sym):
    """crate names in a legacy-mangled symbol (_ZN...E): every path's first part"""
    body = sym[3:]
    parts, i = [], 0
    while i < len(body) and body[i].isdigit():
        m = re.match(r"\d+", body[i:])
        n = int(m.group(0))
        i += len(m.group(0))
        parts.append(body[i:i + n])
        i += n
    out = []
    if not parts:
        return out
    first = parts[0]
    if first.startswith("_$LT$") or first.startswith("$LT$"):
        # <Type as Trait> or <Type>: the paths inside, crate first
        inner = first.replace("_$LT$", "$LT$")
        for p in re.split(r"\$(?:LT|GT|RF|BP|u20|C|u5b|u5d|u7b|u7d|u3b)\$", inner):
            p = p.strip("_.")
            if p and ".." in p:
                out.append(p.split("..")[0])
            elif p and re.fullmatch(r"[a-z_][a-z0-9_]*", p):
                out.append(p)
    else:
        out.append(first)
    return out


def owner(sym):
    # (the name may sit inside another: ?dtor$12@?0?_R... (a cleanup run while unwinding), $ip2state$_R... (its table),
    # switch.table._R... (a function's jump table))
    m = re.search(r"_R(?=[A-Z])", sym)
    if m:
        cs = v0_crates(sym[m.start():])
    elif "_ZN" in sym:
        cs = legacy_crates(sym[sym.find("_ZN"):])
    else:
        return None
    if not cs:
        return None
    for c in cs[1:][::-1]:
        if c not in STD:
            if cs[0] in STD:
                return c
            break
    return cs[0]


def lib_of(obj):
    """the library of a C/assembly object, from the map's Lib:Object column"""
    lib = obj.split(":")[0]
    m = re.match(r"(?:lib)?(.+?)-[0-9a-f]{16}\.rlib$", lib)
    if m:
        return m.group(1)
    return lib.replace(".lib", "") if lib.endswith(".lib") else lib


def main():
    path = sys.argv[1]
    top = int(sys.argv[sys.argv.index("--top") + 1]) if "--top" in sys.argv else 40
    only = sys.argv[sys.argv.index("--crate") + 1] if "--crate" in sys.argv else None
    sec_end, sec_kind = defaultdict(int), {}
    syms = []
    head = True
    for line in open(path, encoding="utf-8", errors="replace"):
        m = re.match(r"\s*([0-9a-f]{4}):([0-9a-f]{8}) ([0-9a-f]{8})H\s+(\S+)\s+(\w+)", line)
        if head and m:
            s, off, ln = int(m.group(1), 16), int(m.group(2), 16), int(m.group(3), 16)
            sec_end[s] = max(sec_end[s], off + ln)
            sec_kind.setdefault(s, m.group(4).split("$")[0])
            continue
        m = re.match(r"\s*([0-9a-f]{4}):([0-9a-f]{8})\s+(\S+)\s+([0-9a-f]{16})\s+(?:f\s+)?(?:i\s+)?(\S+)?", line)
        if m:
            head = False
            s = int(m.group(1), 16)
            if s == 0:
                continue
            syms.append((s, int(m.group(2), 16), m.group(3), m.group(5) or ""))
    syms.sort()
    by_crate = defaultdict(int)
    by_sym = []
    total = defaultdict(int)
    for k, (s, off, name, obj) in enumerate(syms):
        nxt = syms[k + 1][1] if k + 1 < len(syms) and syms[k + 1][0] == s else sec_end.get(s, off)
        size = max(0, nxt - off)
        kind = sec_kind.get(s, "?")
        total[kind] += size
        o = owner(name)
        if "--unwind" in sys.argv and (name.startswith(("?dtor$", "$ehgcr_", "$ip2state$", "$cppxdata$", "$stateUnwindMap$", "$tryMap$", "$handlerMap$"))):
            o = "(unwinding: cleanups and their tables)"
        if o is None:
            if name.startswith(("anon.", "__unnamed", "alloc_", "str.", ".L", "__real@", "__xmm@", "??_")):
                o = f"(no name, {kind})"
            else:
                o = lib_of(obj) if obj and "rcgu" not in obj else f"(other, {kind})"
        by_crate[o] += size
        by_sym.append((size, o, name))
    print(f"sections: " + ", ".join(f"{k} {v / 1e6:.2f} MB" for k, v in sorted(total.items(), key=lambda x: -x[1])))
    print(f"symbols: {len(syms)}; summed: {sum(by_crate.values()) / 1e6:.2f} MB")
    if "--grep" in sys.argv:
        # the symbols whose (mangled) name matches, e.g. --grep "9wgpu_hal6vulkan"
        rx = re.compile(sys.argv[sys.argv.index("--grep") + 1])
        hit = [x for x in by_sym if rx.search(x[2])]
        print(f"{sum(x[0] for x in hit):>12,} bytes in {len(hit)} symbols matching {rx.pattern}")
        return
    if "--versions" in sys.argv:
        # a crate built twice (two versions): its bytes by v0 disambiguator, and which other crates' symbols name each
        name = sys.argv[sys.argv.index("--versions") + 1]
        rx = re.compile(r"C(s[0-9a-zA-Z]*_)" + str(len(name)) + re.escape(name))
        size, users = defaultdict(int), defaultdict(lambda: defaultdict(int))
        for sz, o, n in by_sym:
            ds = set(rx.findall(n))
            for d in ds:
                if o == name:
                    size[d] += sz
                else:
                    users[d][o] += 1
        for d in sorted(set(size) | set(users), key=lambda d: -size[d]):
            print(f"{name} {d}: {size[d]:,} bytes; named by: " + ", ".join(f"{k} {v}" for k, v in sorted(users[d].items(), key=lambda x: -x[1])[:6]))
        return
    if only:
        for size, o, name in sorted((x for x in by_sym if x[1] == only), reverse=True)[:top]:
            print(f"{size:>10,}  {name[:150]}")
        return
    for c, v in sorted(by_crate.items(), key=lambda x: -x[1])[:top]:
        print(f"{v:>12,}  {v / 1e6:6.2f} MB  {c}")


if __name__ == "__main__":
    main()
