# case.py FILE N...: the `case N:` blocks of a decompiled switch (up to the next case label at the same indent)
import re, sys
src = open(sys.argv[1]).read().split('\n')
for n in sys.argv[2:]:
    n = int(n, 0)
    labels = {f'case {n}:', f'case {hex(n)}:'}
    out = []; on = False; ind = None
    for l in src:
        s = l.strip()
        m = re.match(r'(\s*)(case [0-9a-fx]+:|default:)', l)
        if m:
            if on and m.group(1) == ind and s not in labels and not out[-1].strip().startswith('case'):
                break
            if s in labels: on = True; ind = m.group(1)
        if on: out.append(l)
    print(f'--- {sys.argv[1].split("/")[-1]} case {hex(n)}'); print('\n'.join(out))
