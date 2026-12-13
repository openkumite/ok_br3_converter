import os, struct
from pathlib import Path
ELF = os.environ.get('BR3_ELF') or str(Path(__file__).resolve().parents[2] / 'output/raw/disc/SLUS_202.12')
D=open(ELF,'rb').read()
shoff=struct.unpack_from('<I',D,0x20)[0]; shnum=struct.unpack_from('<H',D,0x30)[0]
SECS=[]
for i in range(shnum):
    nm,typ,fl,addr,off,size=struct.unpack_from('<IIIIII',D,shoff+40*i)
    if addr and typ==1: SECS.append((addr,off,size))
def fo(va):
    for a,o,s in SECS:
        if a<=va<a+s: return o+va-a
    return None
def w(va):
    o=fo(va); return struct.unpack_from('<I',D,o)[0] if o is not None else None
