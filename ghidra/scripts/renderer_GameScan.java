import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.address.*;
import ghidra.program.model.mem.*;
import java.io.*;
import java.util.*;

public class renderer_GameScan extends GhidraScript {
    public void run() throws Exception {
        String[] args = getScriptArgs();
        PrintWriter pw = new PrintWriter(new FileWriter(args[0]));
        String mode = args.length > 1 ? args[1] : "xrefs";
        FunctionManager fm = currentProgram.getFunctionManager();
        ReferenceManager rm = currentProgram.getReferenceManager();
        Listing lst = currentProgram.getListing();
        if (mode.equals("xrefs")) {
            long[] targets = {0x35767D4L, 0x6b8f80L, 0x6b8f50L, 0x6b946cL};
            for (long t : targets) {
                pw.println("=== XREFS TO " + Long.toHexString(t) + " ===");
                Set<Long> fns = new LinkedHashSet<>();
                int n = 0;
                for (Reference r : rm.getReferencesTo(toAddr(t))) {
                    n++;
                    Function f = fm.getFunctionContaining(r.getFromAddress());
                    String fn = f == null ? "?" : f.getName() + "@" + f.getEntryPoint();
                    if (n <= 60) pw.println("  " + r.getFromAddress() + " " + r.getReferenceType() + " in " + fn);
                    if (f != null) fns.add(f.getEntryPoint().getOffset());
                }
                pw.println(" count=" + n + " funcs=" + fns.size());
                for (long fa : fns) pw.println(" FUNC " + Long.toHexString(fa));
            }
        } else if (mode.equals("any")) {
            for (int k = 2; k < args.length; k++) {
                long t = Long.decode(args[k]);
                pw.println("=== XREFS TO " + Long.toHexString(t) + " ===");
                for (Reference r : rm.getReferencesTo(toAddr(t))) {
                    Function f = fm.getFunctionContaining(r.getFromAddress());
                    pw.println("  " + r.getFromAddress() + " " + r.getReferenceType() + " in " + (f == null ? "?" : f.getName() + "@" + f.getEntryPoint()));
                }
            }
        } else if (mode.equals("dis")) {
            // args[2] = hex start, args[3] = hex end
            long s = Long.decode(args[2]), e = Long.decode(args[3]);
            for (Address a = toAddr(s); a.getOffset() < e; a = a.add(1)) {
                Instruction ins = lst.getInstructionAt(a);
                if (ins == null) continue;
                pw.println(String.format("%08x %-8s %s", ins.getAddress().getOffset(), ins.getMnemonicString(), ins.toString()));
            }
        } else if (mode.equals("fn")) {
            // args[2..] list of function addresses; print disassembly
            for (int k = 2; k < args.length; k++) {
                Function f = fm.getFunctionContaining(toAddr(Long.decode(args[k])));
                if (f == null) { pw.println("// no fn at " + args[k]); continue; }
                pw.println("// ======== FUNC " + f.getName() + " @ " + f.getEntryPoint() + " ========");
                InstructionIterator it = lst.getInstructions(f.getBody(), true);
                while (it.hasNext()) {
                    Instruction ins = it.next();
                    pw.println(String.format("%08x %-8s %s", ins.getAddress().getOffset(), ins.getMnemonicString(), ins.toString()));
                }
            }
        }
        pw.close();
        println("DONE " + mode);
    }
}
