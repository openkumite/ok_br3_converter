# vu0.py FILE: the decompile with every copFunction(2,0x...) (a VU0 macro instruction) annotated with its mnemonic
import re, sys
S1 = {**{i: f"VADD{'xyzw'[i&3]}" for i in range(0, 4)}, **{i: f"VSUB{'xyzw'[i&3]}" for i in range(4, 8)},
      **{i: f"VMADD{'xyzw'[i&3]}" for i in range(8, 12)}, **{i: f"VMSUB{'xyzw'[i&3]}" for i in range(12, 16)},
      **{i: f"VMAX{'xyzw'[i&3]}" for i in range(16, 20)}, **{i: f"VMINI{'xyzw'[i&3]}" for i in range(20, 24)},
      **{i: f"VMUL{'xyzw'[i&3]}" for i in range(24, 28)}, 0x1c: 'VMULq', 0x1d: 'VMAXi', 0x1e: 'VMULi', 0x1f: 'VMINIi',
      0x20: 'VADDq', 0x21: 'VMADDq', 0x22: 'VADDi', 0x23: 'VMADDi', 0x24: 'VSUBq', 0x25: 'VMSUBq', 0x26: 'VSUBi',
      0x27: 'VMSUBi', 0x28: 'VADD', 0x29: 'VMADD', 0x2a: 'VMUL', 0x2b: 'VMAX', 0x2c: 'VSUB', 0x2d: 'VMSUB',
      0x2e: 'VOPMSUB', 0x2f: 'VMINI', 0x30: 'VIADD', 0x31: 'VISUB', 0x32: 'VIADDI', 0x34: 'VIAND', 0x35: 'VIOR',
      0x38: 'VCALLMS', 0x39: 'VCALLMSR'}
S2 = {**{i: f"VADDA{'xyzw'[i&3]}" for i in range(0, 4)}, **{i: f"VSUBA{'xyzw'[i&3]}" for i in range(4, 8)},
      **{i: f"VMADDA{'xyzw'[i&3]}" for i in range(8, 12)}, **{i: f"VMSUBA{'xyzw'[i&3]}" for i in range(12, 16)},
      0x10: 'VITOF0', 0x11: 'VITOF4', 0x12: 'VITOF12', 0x13: 'VITOF15', 0x14: 'VFTOI0', 0x15: 'VFTOI4',
      0x16: 'VFTOI12', 0x17: 'VFTOI15', **{0x18 + i: f"VMULA{'xyzw'[i]}" for i in range(4)}, 0x1c: 'VMULAq',
      0x1d: 'VABS', 0x1e: 'VMULAi', 0x1f: 'VCLIPw', 0x20: 'VADDAq', 0x21: 'VMADDAq', 0x22: 'VADDAi', 0x23: 'VMADDAi',
      0x24: 'VSUBAq', 0x25: 'VMSUBAq', 0x26: 'VSUBAi', 0x27: 'VMSUBAi', 0x28: 'VADDA', 0x29: 'VMADDA', 0x2a: 'VMULA',
      0x2c: 'VSUBA', 0x2d: 'VMSUBA', 0x2e: 'VOPMULA', 0x2f: 'VNOP', 0x30: 'VMOVE', 0x31: 'VMR32', 0x34: 'VLQI',
      0x35: 'VSQI', 0x36: 'VLQD', 0x37: 'VSQD', 0x38: 'VDIV', 0x39: 'VSQRT', 0x3a: 'VRSQRT', 0x3b: 'VWAITQ',
      0x3c: 'VMTIR', 0x3d: 'VMFIR', 0x3e: 'VILWR', 0x3f: 'VISWR', 0x40: 'VRNEXT', 0x41: 'VRGET', 0x42: 'VRINIT',
      0x43: 'VRXOR'}
def name(x):
    dest = ''.join(c for i, c in enumerate('xyzw') if (x >> (24 - i)) & 1)
    ft, fs, fd = (x >> 16) & 31, (x >> 11) & 31, (x >> 6) & 31
    if (x & 0x3f) >= 0x3c:
        m = S2.get(((x & 0x7c0) >> 4) | (x & 3), '?')
        return f"{m}.{dest} vf{ft}, vf{fs}"
    m = S1.get(x & 0x3f, '?')
    return f"{m}.{dest} vf{fd}, vf{fs}, vf{ft}"
src = open(sys.argv[1]).read()
print(re.sub(r'copFunction\(2,0x([0-9a-f]+)\);', lambda m: f"copFunction(2,0x{m.group(1)}); /* {name(int(m.group(1), 16))} */", src))
