# vu.py ADDR COUNT [START]: COUNT VU micro instruction pairs stored at ADDR in SLUS_202.12 (an MPG block's data),
# numbered from START: lower | upper, the upper's flags (I E M D T) and, with I, the lower word as a float
import os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from elf import w
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'vu0.py')).read().split('\nsrc = ')[0])
def dest(x): return ''.join(c for i, c in enumerate('xyzw') if (x >> (24 - i)) & 1)
def s11(x): x &= 0x7ff; return x - 0x800 if x & 0x400 else x
LOWER = {0x00: 'LQ', 0x01: 'SQ', 0x04: 'ILW', 0x05: 'ISW', 0x08: 'IADDIU', 0x09: 'ISUBIU', 0x10: 'FCEQ', 0x11: 'FCSET',
         0x12: 'FCAND', 0x13: 'FCOR', 0x14: 'FSEQ', 0x15: 'FSSET', 0x16: 'FSAND', 0x17: 'FSOR', 0x18: 'FMEQ', 0x1a: 'FMAND',
         0x1b: 'FMOR', 0x1c: 'FCGET', 0x20: 'B', 0x21: 'BAL', 0x24: 'JR', 0x25: 'JALR', 0x28: 'IBEQ', 0x29: 'IBNE',
         0x2c: 'IBLTZ', 0x2d: 'IBGTZ', 0x2e: 'IBLEZ', 0x2f: 'IBGEZ'}
def lower(x, pc):
    op = x >> 25
    it, is_, d = (x >> 16) & 31, (x >> 11) & 31, dest(x)
    if op == 0x40:
        f = x & 0x3f
        if f == 0x30: return f"IADD vi{(x >> 6) & 31}, vi{is_}, vi{it}"
        if f == 0x31: return f"ISUB vi{(x >> 6) & 31}, vi{is_}, vi{it}"
        if f == 0x32: return f"IADDI vi{it}, vi{is_}, {((x >> 6) & 31) - 32 if (x >> 6) & 16 else (x >> 6) & 31}"
        if f == 0x34: return f"IAND vi{(x >> 6) & 31}, vi{is_}, vi{it}"
        if f == 0x35: return f"IOR vi{(x >> 6) & 31}, vi{is_}, vi{it}"
        n = name(x)
        if n.startswith('VDIV') or n.startswith('VSQRT') or n.startswith('VRSQRT'):
            fsf, ftf = 'xyzw'[(x >> 21) & 3], 'xyzw'[(x >> 23) & 3]
            return f"{n.split('.')[0][1:]} Q, vf{is_}.{fsf}, vf{it}.{ftf}"
        if 'MTIR' in n: return f"MTIR vi{it}, vf{is_}.{'xyzw'[(x >> 21) & 3]}"
        if 'MFIR' in n: return f"MFIR.{d} vf{it}, vi{is_}"
        if 'LQI' in n: return f"LQI.{d} vf{it}, (vi{is_}++)"
        if 'SQI' in n: return f"SQI.{d} vf{is_}, (vi{it}++)"
        if 'LQD' in n: return f"LQD.{d} vf{it}, (--vi{is_})"
        if 'SQD' in n: return f"SQD.{d} vf{is_}, (--vi{it})"
        return n[1:] if n.startswith('V') else n
    if op not in LOWER: return f"?{x:#010x}"
    m = LOWER[op]
    if m == 'LQ': return f"LQ.{d} vf{it}, {s11(x)}(vi{is_})"
    if m == 'SQ': return f"SQ.{d} vf{is_}, {s11(x)}(vi{it})"
    if m in ('ILW', 'ISW'): return f"{m}.{d} vi{it}, {s11(x)}(vi{is_})"
    if m in ('IADDIU', 'ISUBIU'): return f"{m} vi{it}, vi{is_}, {(x & 0x7ff) | ((x >> 10) & 0x7800)}"
    if m in ('B', 'BAL'): return f"{m} vi{it}, {pc + 1 + s11(x):#x}" if m == 'BAL' else f"B {pc + 1 + s11(x):#x}"
    if m.startswith('IB'): return f"{m} vi{it}, vi{is_}, {pc + 1 + s11(x):#x}"
    if m in ('JR', 'JALR'): return f"{m} vi{is_}"
    return f"{m} {x & 0xffffff:#x}"
addr, n = int(sys.argv[1], 0), int(sys.argv[2], 0)
start = int(sys.argv[3], 0) if len(sys.argv) > 3 else 0
for i in range(n):
    lo, up = w(addr + 8 * i), w(addr + 8 * i + 4)
    flags = ''.join(c for b, c in zip((31, 30, 29, 28, 27), 'IEMDT') if (up >> b) & 1)
    u = name(up & 0x07ffffff)
    if (up & 0x3f) == 0x3f and ((up >> 6) & 31) == 0xb: u = 'NOP'
    l = f"LOI {struct.unpack('<f', struct.pack('<I', lo))[0]!r}" if up >> 31 else lower(lo, start + i)
    print(f"{start + i:#05x}  {l:42s} | {u} {flags}")
