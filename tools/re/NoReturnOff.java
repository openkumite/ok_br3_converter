// pre-script: no non-returning function discovery (it cuts bodies after calls into the operand decoders)
import ghidra.app.script.GhidraScript;
public class NoReturnOff extends GhidraScript {
    public void run() throws Exception {
        setAnalysisOption(currentProgram, "Non-Returning Functions - Discovered", "false");
    }
}
