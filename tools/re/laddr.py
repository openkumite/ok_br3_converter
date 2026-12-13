# laddr.py ADDR...: every lui/addiu (or lui/ori) pair in the executable that builds ADDR (a function's address taken)
import struct, sys
from elf import D, SECS
for t in (int(x, 16) for x in sys.argv[1:]):
    hi = (t + 0x8000) >> 16
    lo = (t - (hi << 16)) & 0xffff
    for a, o, s in SECS:
        for i in range(0, s - 3, 4):
            v = struct.unpack_from('<I', D, o + i)[0]
            if (v >> 26) == 9 and (v & 0xffff) == lo:
                rs = (v >> 21) & 31
                for k in range(1, 12):
                    if i - 4 * k < 0: break
                    u = struct.unpack_from('<I', D, o + i - 4 * k)[0]
                    if (u >> 26) == 0xf and (u & 0xffff) == hi and ((u >> 16) & 31) == rs:
                        print(f"{t:#x}: built at {a + i:#x}")
                        break
