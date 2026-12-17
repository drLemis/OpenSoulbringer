import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
public class ListFuncs extends GhidraScript {
    public void run() throws Exception {
        long lo = Long.parseLong(getScriptArgs()[0], 16);
        long hi = Long.parseLong(getScriptArgs()[1], 16);
        FunctionManager fm = currentProgram.getFunctionManager();
        for (Function f : fm.getFunctions(true)) {
            long e = f.getEntryPoint().getOffset();
            if (e >= lo && e <= hi) println("LF " + Long.toHexString(e) + " size=0x" + Long.toHexString(f.getBody().getNumAddresses()) + " " + f.getName());
        }
    }
}
