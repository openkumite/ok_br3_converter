// Decompiles the call closure of the functions in file arg0 into dir arg1 (<addr>.c) and writes arg1/graph.txt
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import java.nio.file.*;
import java.util.*;
public class Closure extends GhidraScript {
    public void run() throws Exception {
        String[] a = getScriptArgs();
        int maxDepth = a.length > 2 ? Integer.parseInt(a[2]) : 99;
        for (Function g : currentProgram.getFunctionManager().getFunctions(true)) { if (g.hasNoReturn()) g.setNoReturn(false); }
        DecompInterface di = new DecompInterface(); di.openProgram(currentProgram);
        Files.createDirectories(Paths.get(a[1]));
        Deque<Object[]> q = new ArrayDeque<>(); Set<Long> seen = new HashSet<>();
        for (String l : Files.readAllLines(Paths.get(a[0]))) { l = l.trim(); if (!l.isEmpty()) q.add(new Object[]{Long.parseLong(l.replace("0x",""),16), 0}); }
        StringBuilder graph = new StringBuilder();
        while (!q.isEmpty()) {
            Object[] e = q.poll(); long off = (Long)e[0]; int depth = (Integer)e[1];
            if (!seen.add(off)) continue;
            Address ad = toAddr(off);
            Function f = getFunctionAt(ad);
            if (f == null) { disassemble(ad); f = createFunction(ad, null); }
            if (f == null) continue;
            DecompileResults r = di.decompileFunction(f, 120, monitor);
            String c = r.decompileCompleted() ? r.getDecompiledFunction().getC() : ("// failed: " + r.getErrorMessage());
            Files.write(Paths.get(a[1], String.format("%08x.c", off)), c.getBytes());
            graph.append(String.format("%08x %d %d", off, depth, c.split("\n").length));
            // function pointers taken in the body (task updates, callbacks)
            for (Address ia : f.getBody().getAddresses(true)) {
                for (ghidra.program.model.symbol.Reference rf : getReferencesFrom(ia)) {
                    Address to = rf.getToAddress();
                    if (to.getOffset() >= 0x100000L && to.getOffset() < 0x1f1884L && getFunctionAt(to) != null && !rf.getReferenceType().isCall()) {
                        long co = to.getOffset(); graph.append(String.format(" *%08x", co));
                        if (depth + 1 <= maxDepth) q.add(new Object[]{co, depth + 1});
                    }
                }
            }
            for (Function callee : f.getCalledFunctions(monitor)) {
                long co = callee.getEntryPoint().getOffset();
                graph.append(String.format(" %08x", co));
                if (depth + 1 <= maxDepth) q.add(new Object[]{co, depth + 1});
            }
            graph.append("\n");
        }
        Files.write(Paths.get(a[1], "graph.txt"), graph.toString().getBytes());
    }
}
