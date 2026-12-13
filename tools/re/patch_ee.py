# a copy of the executable with the EE's 128-bit and MMI moves turned into MIPS64 equivalents (decompiling only)
import struct, sys
src, dst = sys.argv[1], sys.argv[2]
d = bytearray(open(src, 'rb').read())
shoff = struct.unpack_from('<I', d, 0x20)[0]; shnum = struct.unpack_from('<H', d, 0x30)[0]
n = 0
for i in range(shnum):
    nm, typ, fl, addr, off, size = struct.unpack_from('<IIIIII', d, shoff + 40 * i)
    if not (fl & 4) or typ != 1 or addr == 0: continue   # executable PROGBITS
    for o in range(off, off + size, 4):
        w = struct.unpack_from('<I', d, o)[0]; op = w >> 26
        if op == 0x1f: w = (0x3f << 26) | (w & 0x3ffffff); n += 1        # sq -> sd
        elif op == 0x1e: w = (0x37 << 26) | (w & 0x3ffffff); n += 1      # lq -> ld
        elif op == 0x1c and (w & 0x3f) == 0x29 and ((w >> 6) & 0x1f) == 0x12:  # por -> or
            w = (w & ~0xfc00003f & 0xffffffff) | 0x25; w &= 0x03ffffff; n += 1
        elif op == 0 and (w & 0x3f) in (0x18, 0x19) and (w >> 11) & 0x1f:   # 3-operand mult(u) rd,rs,rt -> mul rd,rs,rt
            w = (0x1c << 26) | (w & 0x03fff800) | 0x02; n += 1
        elif op == 0x1c and (w & 0x3f) in (0x18, 0x19, 0x1a, 0x1b):         # mult1/multu1/div1/divu1 -> pipeline 0
            w = (w & 0x03ffffff) & ~0x3f | (w & 0x3f); w &= 0x03ffffff; n += 1
        struct.pack_into('<I', d, o, w)
open(dst, 'wb').write(d); print('patched', n)
