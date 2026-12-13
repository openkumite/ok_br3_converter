# ee.py ADDR [N]: N instructions of SLUS_202.12 at ADDR: r2's MIPS listing with the EE's own instructions decoded
# (lq / sq, lqc2 / sqc2, qmfc2 / qmtc2, cfc2 / ctc2, the VU0 macro instructions; vu0.py's names)
import os, re, subprocess, sys
sys.path.insert(0, os.path.dirname(__file__))
from elf import ELF, w
# vu0.py's tables and name() (the file runs on its own argument; only its definitions are taken)
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'vu0.py')).read().split('\nsrc = ')[0])
vname = name
R = ['zero','at','v0','v1','a0','a1','a2','a3','t0','t1','t2','t3','t4','t5','t6','t7','s0','s1','s2','s3','s4','s5','s6','s7','t8','t9','k0','k1','gp','sp','fp','ra']
def simm(x): return x - 0x10000 if x & 0x8000 else x
def ee(x):
    op, rs, rt = x >> 26, (x >> 21) & 31, (x >> 16) & 31
    imm = simm(x & 0xffff)
    if op == 0 and (x & 0x3f) in (0x18, 0x19) and (x >> 11) & 31:
        return f"{'mult' if x & 1 == 0 else 'multu'} {R[(x >> 11) & 31]}, {R[rs]}, {R[rt]}"
    if op == 0x1c and (x & 0x3f) in (0x18, 0x19):
        return f"{'mult1' if x & 1 == 0 else 'multu1'} {R[(x >> 11) & 31]}, {R[rs]}, {R[rt]}"
    if op == 0x1e: return f"lq {R[rt]}, {imm:#x}({R[rs]})"
    if op == 0x1f: return f"sq {R[rt]}, {imm:#x}({R[rs]})"
    if op == 0x36: return f"lqc2 vf{rt}, {imm:#x}({R[rs]})"
    if op == 0x3e: return f"sqc2 vf{rt}, {imm:#x}({R[rs]})"
    if op == 0x12:
        if rs >= 0x10: return vname(x)
        rd = (x >> 11) & 31
        return {1: f"qmfc2 {R[rt]}, vf{rd}", 5: f"qmtc2 {R[rt]}, vf{rd}", 2: f"cfc2 {R[rt]}, vi{rd}", 6: f"ctc2 {R[rt]}, vi{rd}"}.get(rs, None)
    if op == 0x1c:
        f = x & 0x3f
        rd = (x >> 11) & 31
        sa = (x >> 6) & 31
        return f"mmi f{f:#x} sa{sa:#x} {R[rd]}, {R[rs]}, {R[rt]}"
    return None
addr = int(sys.argv[1], 0); n = int(sys.argv[2]) if len(sys.argv) > 2 else 60
binp = ELF
out = subprocess.run(['r2', '-q', '-e', 'scr.color=0', '-e', 'asm.bytes=false', '-e', 'asm.comments=false', '-e', 'asm.lines=false', '-e', 'asm.xrefs=false', '-c', f'pd {n} @ {addr}', binp], capture_output=True, text=True).stdout
for line in out.splitlines():
    m = re.match(r'\s*0x([0-9a-f]+)\s+(.*)', line)
    if not m:
        continue
    a = int(m.group(1), 16)
    d = ee(w(a))
    print(f"{a:#010x}  {d if d else m.group(2)}")
