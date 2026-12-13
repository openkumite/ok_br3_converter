# closure.py LO HI ROOT...: the functions reached by jal from ROOTs (followed only inside [LO, HI)), with their sizes
# (instructions to the first jr ra that ends the function: a rough count) and the calls that leave the range
import struct, sys
from elf import w
lo, hi = int(sys.argv[1], 16), int(sys.argv[2], 16)
roots = [int(x, 16) for x in sys.argv[3:]]
def body(f):
    calls, a, n = [], f, 0
    # to the function's end: the next prologue (addiu sp, sp, -x) after a jr ra
    seen_jr = False
    while n < 20000:
        x = w(a)
        if x is None: break
        if seen_jr and (x >> 16) == 0x27bd and (x & 0x8000): break
        if x == 0x03e00008: seen_jr = True
        if (x >> 26) == 3: calls.append((x & 0x3ffffff) << 2)
        a += 4; n += 1
    return n, calls
done, todo, outside = {}, list(roots), {}
while todo:
    f = todo.pop()
    if f in done: continue
    n, calls = body(f)
    done[f] = (n, sorted(set(calls)))
    for c in calls:
        if lo <= c < hi:
            todo.append(c)
        else:
            outside[c] = outside.get(c, 0) + 1
tot = sum(v[0] for v in done.values())
print(f"{len(done)} functions, {tot} instructions")
for f in sorted(done):
    print(f"{f:#x} {done[f][0]}")
print("outside:", " ".join(f"{c:#x}" for c in sorted(outside)))
