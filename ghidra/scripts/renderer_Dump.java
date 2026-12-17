import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.address.*;
import ghidra.program.model.mem.*;
import java.io.*;
import java.util.*;
import java.nio.file.*;

public class renderer_Dump extends GhidraScript {
    public void run() throws Exception {
        String outPath = "C:\\Users\\Lemis\\AppData\\Local\\Temp\\opencode\\d3d7_decomp.txt";
        String tsvPath = "C:\\Users\\Lemis\\AppData\\Local\\Temp\\opencode\\d3d7_exports.tsv";
        if (getScriptArgs().length > 0) outPath = getScriptArgs()[0];
        if (getScriptArgs().length > 1) tsvPath = getScriptArgs()[1];
        PrintWriter pw = new PrintWriter(new FileWriter(outPath));
        DecompInterface di = new DecompInterface();
        di.openProgram(currentProgram);
        FunctionManager fm = currentProgram.getFunctionManager();
        SymbolTable st = currentProgram.getSymbolTable();
        Listing lst = currentProgram.getListing();

        List<String[]> exps = new ArrayList<>();
        for (String line : Files.readAllLines(Paths.get(tsvPath))) {
            String[] p = line.split("\t");
            exps.add(p); // name, ord, va
        }

        pw.println("=== EXPORTS ===");
        Set<Long> expSet = new LinkedHashSet<>();
        for (String[] e : exps) {
            long va = Long.decode(e[2]);
            expSet.add(va);
            Function f = fm.getFunctionAt(toAddr(va));
            if (f == null) {
                pw.println("NOFUNC " + e[0] + " " + e[2]);
                continue;
            }
            // callers
            List<String> callers = new ArrayList<>();
            for (Reference r : getReferencesTo(toAddr(va))) {
                if (r.getReferenceType().isCall() || r.getReferenceType().isJump()) {
                    Function cf = fm.getFunctionContaining(r.getFromAddress());
                    callers.add((cf == null ? "?" : cf.getName() + "@" + cf.getEntryPoint()) + " from " + r.getFromAddress());
                }
            }
            // direct calls and string/global refs in function
            List<String> calls = new ArrayList<>();
            Set<String> strs = new LinkedHashSet<>();
            Set<String> globals = new LinkedHashSet<>();
            InstructionIterator it = lst.getInstructions(f.getBody(), true);
            while (it.hasNext()) {
                Instruction ins = it.next();
                if (ins.getFlowType().isCall()) {
                    for (Reference r : ins.getReferencesFrom()) {
                        if (r.getReferenceType().isCall()) {
                            Function tf = fm.getFunctionAt(r.getToAddress());
                            String tn = tf == null ? "?" : tf.getName();
                            calls.add(tn + "@" + r.getToAddress());
                        }
                    }
                }
                for (Reference r : ins.getReferencesFrom()) {
                    Address ta = r.getToAddress();
                    Data d = lst.getDataAt(ta);
                    if (d != null && d.hasStringValue()) {
                        String sv = (String)d.getValue();
                        if (sv.length() > 60) sv = sv.substring(0, 60);
                        strs.add(sv.replace("\n", "\\n"));
                    } else if (!r.getReferenceType().isCall() && !r.getReferenceType().isJump() && r.getReferenceType().isData()) {
                        if (ta.getOffset() >= 0x1000 && !ta.isExternalAddress()) globals.add(Long.toString(ta.getOffset(), 16));
                    }
                }
            }
            pw.println(String.format("EXP %s ord=%s va=%s size=0x%x callers=[%s] calls=[%s] strs=[%s] globals=[%s]",
                e[0], e[1], e[2], f.getBody().getNumAddresses(),
                String.join(";", callers), String.join(";", calls), String.join(";", strs), String.join(";", globals)));
        }
        pw.println("=== DECOMP ===");
        for (String[] e : exps) {
            long va = Long.decode(e[2]);
            Function f = fm.getFunctionAt(toAddr(va));
            if (f == null) continue;
            pw.println("\n// ================= EXPORT " + e[0] + " ord=" + e[1] + " @ " + e[2] + " =================");
            DecompileResults res = di.decompileFunction(f, 120, monitor);
            if (res != null && res.decompileCompleted()) {
                pw.println(res.getDecompiledFunction().getC());
            } else {
                pw.println("// DECOMP FAILED " + (res == null ? "null" : res.getErrorMessage()));
            }
        }
        // helper decompilation for all non-export, non-lib functions referenced from exports (direct callees)
        pw.println("=== HELPER DECOMP ===");
        Set<Long> helpers = new LinkedHashSet<>();
        for (String[] e : exps) {
            long va = Long.decode(e[2]);
            Function f = fm.getFunctionAt(toAddr(va));
            if (f == null) continue;
            for (Function h : f.getCalledFunctions(monitor)) {
                if (!expSet.contains(h.getEntryPoint().getOffset()) && !h.isExternal() && !h.isThunk()
                    && h.getEntryPoint().getOffset() >= 0x10001000) {
                    helpers.add(h.getEntryPoint().getOffset());
                }
            }
        }
        for (long hva : helpers) {
            Function h = fm.getFunctionAt(toAddr(hva));
            pw.println("\n// ================= HELPER " + h.getName() + " @ " + h.getEntryPoint() + " =================");
            DecompileResults res = di.decompileFunction(h, 120, monitor);
            if (res != null && res.decompileCompleted()) {
                pw.println(res.getDecompiledFunction().getC());
            } else {
                pw.println("// DECOMP FAILED " + (res == null ? "null" : res.getErrorMessage()));
            }
        }
        pw.close();
        println("WROTE " + outPath + " helpers=" + helpers.size());
    }
}
