# sig.py DIS FUNCS...: each function's guessed signature from the disassembly DIS (ee.py's listing of the code):
# its integer arguments (a0-a3, t0-t3 read before written), its float arguments (f12-f19), and its result (v0 or
# f0 read by any caller after the call). Prints "addr ints floats ret".
import re, sys
lines = {}
for l in open(sys.argv[1]):
    m = re.match(r'0x([0-9a-f]+)\s+(.*)', l.strip())
    if m:
        lines[int(m.group(1), 16)] = m.group(2)
IARGS = ['a0', 'a1', 'a2', 'a3', 't0', 't1', 't2', 't3']
FARGS = ['f12', 'f13', 'f14', 'f15', 'f16', 'f17', 'f18', 'f19']
STORE = re.compile(r'^(sw|sh|sb|sd|sq|swc1|sqc2|swl|swr|sdl|sdr|usw)\b')
BRANCH = re.compile(r'^(b\w*|j|jr|jalr|teq|tne|bc1\w*)\b')
def regs(s):
    return re.findall(r'\b(zero|at|v[01]|a[0-3]|t[0-9]|s[0-8]|k[01]|gp|sp|fp|ra|f\d+|vf\d+|vi\d+)\b', s)
def rw(ins):
    """(reads, writes) of an instruction's text"""
    op = ins.split()[0] if ins.split() else ''
    rest = ins[len(op):]
    rs = regs(rest)
    if not rs:
        return [], []
    if STORE.match(op) or BRANCH.match(op) or op.startswith('c.') or op in ('mtc1', 'ctc1', 'qmtc2', 'ctc2', 'mthi', 'mtlo', 'mtsab'):
        if op in ('mtc1', 'ctc1'):
            return rs[:1], rs[1:]
        return rs, []
    if op in ('div', 'divu', 'div1', 'divu1') or (op in ('mult', 'multu') and len(rs) == 2):
        return rs, []
    if op == 'lqc2':
        return rs[1:], []
    if op.startswith('V') or op.startswith('v'):
        return [], []
    return rs[1:], rs[:1]
def body(f):
    a, out, seen_jr = f, [], False
    while a in lines and len(out) < 20000:
        t = lines[a]
        if seen_jr and re.match(r'addiu sp, sp, -', t):
            break
        if t.startswith('jr ra'):
            seen_jr = True
        out.append((a, t))
        a += 4
    return out
def args(f):
    b = body(f)
    written, ints, floats = set(), set(), set()
    pending = None
    for i, (a, t) in enumerate(b):
        r, wr = rw(t)
        for x in r:
            if x not in written:
                if x in IARGS: ints.add(x)
                if x in FARGS: floats.add(x)
        for x in wr:
            written.add(x)
        if pending is not None and i == pending:
            written.update(IARGS + FARGS + ['v0', 'v1', 'f0', 'f1'])
            pending = None
        if t.startswith('jal ') or t.startswith('jalr'):
            pending = i + 1
    ni = max([IARGS.index(x) + 1 for x in ints], default=0)
    nf = max([FARGS.index(x) + 1 for x in floats], default=0)
    return ni, nf
callers = {}
for a, t in lines.items():
    m = re.match(r'jal 0x([0-9a-f]+)$', t)
    if m:
        callers.setdefault(int(m.group(1), 16), []).append(a)
def ret(f):
    kinds = set()
    for c in callers.get(f, []):
        a = c + 8
        for _ in range(40):
            t = lines.get(a)
            if t is None: break
            r, wr = rw(t)
            if 'v0' in r: kinds.add('u32'); break
            if 'f0' in r: kinds.add('f32'); break
            if 'v0' in wr or 'f0' in wr: break
            if t.startswith('jal') or t.startswith('jr') or t.startswith('b ') or t.startswith('j '):
                break
            a += 4
    if 'f32' in kinds: return 'f32'
    if 'u32' in kinds: return 'u32'
    return '()'
for x in sys.argv[2:]:
    f = int(x, 16)
    ni, nf = args(f)
    print(f"{f:#x} {ni} {nf} {ret(f)}")
