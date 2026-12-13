# xref.py ADDR...: every jal to ADDR and every word equal to ADDR in the executable's sections
import struct, sys
from elf import D, SECS
for t in (int(x, 16) for x in sys.argv[1:]):
    jal = 0x0c000000 | (t >> 2)
    for a, o, s in SECS:
        for i in range(0, s - 3, 4):
            v = struct.unpack_from('<I', D, o + i)[0]
            if v == jal:
                print(f"{t:#x}: jal at {a + i:#x}")
            elif v == t:
                print(f"{t:#x}: word at {a + i:#x}")
