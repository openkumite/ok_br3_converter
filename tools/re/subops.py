import sys; sys.path.insert(0, sys.argv[1]); from elf import *
# each op handler: lbu vX,1(..) ; sltiu v0,vX,N ; ... lui v0,0x20 ; addiu v0,v0,imm -> table of N entries
res={}
for op in range(45):
    h=w(0x1f64a0+4*op); n=None; tab=None; hi=None
    for k in range(0,80):
        ins=w(h+4*k); opc=ins>>26
        if opc==0x0b and n is None: n=ins&0xffff   # sltiu
        if opc==0x0f: hi=(ins&0xffff)<<16           # lui
        if opc==0x09 and hi is not None and n is not None: # addiu
            tab=(hi+((ins&0xffff)^0x8000)-0x8000)&0xffffffff; break
    subs=[w(tab+4*i) for i in range(n)] if tab else []
    res[op]=(h,n,tab,subs)
    print('op%02x handler %#x subs %s table %s' % (op,h,n,hex(tab) if tab else None))
import json; json.dump({('%02x'%k):[v[0],v[1],v[2],v[3]] for k,v in res.items()}, open(sys.argv[1]+'/subops.json','w'))
