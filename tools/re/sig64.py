# sig64.py DIS FUNCS...: which integer argument registers each function uses as 64-bit values (doubleword shifts,
# arithmetic, sd/sq stores, MMI ops) before writing them, following `move` copies
import re, sys
sys.argv, dis, funcs = sys.argv[:1], sys.argv[1], sys.argv[2:]
exec(open('sig.py').read().split('callers = {}')[0].replace("open(sys.argv[1])", "open(dis)"))
OPS64 = re.compile(r'^(dsll|dsrl|dsra|dsll32|dsrl32|dsra32|dsllv|dsrlv|dsrav|daddu|dsubu|daddiu|dadd|dsub|sd|sq|p\w+|mmi|dmult|ddiv)\b')
for x in funcs:
    f = int(x, 16)
    b = body(f)
    alias = {r: r for r in IARGS}  # register -> the argument it holds
    wide = set()
    dead = set()
    for a, t in b:
        op = t.split()[0] if t.split() else ''
        r, wr = rw(t)
        if OPS64.match(op):
            used = r[:1] if op in ('sd', 'sq') else r
            for reg in used:
                if reg in alias and alias[reg] not in dead:
                    wide.add(alias[reg])
        m = re.match(r'move (\w+), (\w+)$', t)
        if m and m.group(2) in alias:
            alias[m.group(1)] = alias[m.group(2)]
            continue
        for reg in wr:
            if reg in alias:
                del alias[reg]
        if t.startswith('jal'):
            break
    if wide:
        print(x, " ".join(sorted(wide, key=IARGS.index)))
