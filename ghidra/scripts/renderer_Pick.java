import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.mem.*;
import java.io.*;

public class renderer_Pick extends GhidraScript {
    public void run() throws Exception {
        String[] args = getScriptArgs();
        PrintWriter pw = new PrintWriter(new FileWriter(args[0]));
        DecompInterface di = new DecompInterface();
        di.openProgram(currentProgram);
        FunctionManager fm = currentProgram.getFunctionManager();
        SymbolTable st = currentProgram.getSymbolTable();
        if (args.length > 1 && args[1].equals("list")) {
            for (Function f : fm.getFunctions(true)) {
                if (f.isExternal() || f.isThunk()) continue;
                Symbol s = st.getPrimarySymbol(f.getEntryPoint());
                pw.println(String.format("%s %s size=0x%x", s == null ? "?" : s.getName(), f.getEntryPoint(), f.getBody().getNumAddresses()));
            }
            pw.close();
            return;
        }
        for (int i = 1; i < args.length; i++) {
            long va = Long.decode(args[i]);
            Function f = fm.getFunctionContaining(toAddr(va));
            if (f == null) { pw.println("// no function at " + args[i]); continue; }
            pw.println("\n// ================= PICK " + st.getPrimarySymbol(f.getEntryPoint()).getName() + " @ " + f.getEntryPoint() + " (asked " + args[i] + ") =================");
            DecompileResults res = di.decompileFunction(f, 120, monitor);
            if (res != null && res.decompileCompleted()) {
                pw.println(res.getDecompiledFunction().getC());
            } else {
                pw.println("// DECOMP FAILED " + (res == null ? "null" : res.getErrorMessage()));
            }
        }
        pw.close();
        println("DONE");
    }
}
