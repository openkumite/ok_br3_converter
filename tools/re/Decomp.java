// Decompiles functions at the addresses in the file named by the script argument into OUT/<addr>.c
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import java.io.*;
import java.nio.file.*;
public class Decomp extends GhidraScript {
    public void run() throws Exception {
        String[] a = getScriptArgs();
        java.util.List<String> lines = Files.readAllLines(Paths.get(a[0]));
        File out = new File(a[1]); out.mkdirs();
        for (Function g : currentProgram.getFunctionManager().getFunctions(true)) { if (g.hasNoReturn()) g.setNoReturn(false); }
        DecompInterface di = new DecompInterface();
        di.openProgram(currentProgram);
        for (String l : lines) {
            l = l.trim(); if (l.isEmpty()) continue;
            Address ad = toAddr(Long.parseLong(l.replace("0x", ""), 16));
            Function f = getFunctionAt(ad);
            if (f == null) { disassemble(ad); f = createFunction(ad, null); }
            if (f == null) f = getFunctionContaining(ad);
            if (f == null) { println("no function at " + l); continue; }
            DecompileResults r = di.decompileFunction(f, 120, monitor);
            String c = r.decompileCompleted() ? r.getDecompiledFunction().getC() : ("// failed: " + r.getErrorMessage());
            Files.write(Paths.get(a[1], String.format("%08x.c", ad.getOffset())), c.getBytes());
        }
    }
}
