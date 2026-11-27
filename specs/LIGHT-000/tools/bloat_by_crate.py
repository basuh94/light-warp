"""Sums PDB section contributions per crate (from `llvm-pdbutil dump --modules/--section-contribs`)."""
import collections
import re
import sys

modules_path, contribs_path = sys.argv[1], sys.argv[2]

crate_of = {}
mod_re = re.compile(r"^\s*Mod (\d+) \| `([^`]*)`")
obj_re = re.compile(r"^\s*Obj: `([^`]*)`")
current = None
for line in open(modules_path, encoding="utf-8", errors="replace"):
    m = mod_re.match(line)
    if m:
        current = int(m.group(1))
        name = m.group(2)
        continue
    m = obj_re.match(line)
    if m and current is not None:
        obj = m.group(1).replace("\\", "/")
        base = obj.rsplit("/", 1)[-1]
        if base.endswith(".rlib"):
            crate = re.sub(r"^lib(.*)-[0-9a-f]{16}\.rlib$", r"\1", base)
        elif base.endswith(".lib"):
            crate = "native:" + base
        elif "warp_oss" in base:
            crate = "warp_oss (bin)"
        else:
            crate = "other:" + base
        crate_of[current] = crate
        current = None

sizes = collections.defaultdict(lambda: collections.Counter())
sc_re = re.compile(r"SC\[(\.[a-z$A-Z0-9]+)\]\s*\| mod = (\d+), [0-9a-f]+:[0-9a-f]+, size = (\d+)")
for line in open(contribs_path, encoding="utf-8", errors="replace"):
    m = sc_re.search(line)
    if m:
        section, mod, size = m.group(1), int(m.group(2)), int(m.group(3))
        sizes[crate_of.get(mod, f"mod{mod}")][section] += size

totals = sorted(sizes.items(), key=lambda kv: -sum(kv[1].values()))
grand = sum(sum(c.values()) for _, c in totals)
print(f"{'crate':40} {'total MB':>9} {'.text':>8} {'.rdata':>8}")
for crate, c in totals:
    t = sum(c.values())
    print(f"{crate[:40]:40} {t/1e6:9.1f} {c['.text']/1e6:8.1f} {c['.rdata']/1e6:8.1f}")
print(f"{'TOTAL':40} {grand/1e6:9.1f}")
