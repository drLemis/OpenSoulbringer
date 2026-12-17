// Temp Ghidra Java query helper for Phase 2.2 analysis.
//@category Soulbringer
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.mem.*;
import java.util.*;

public class SbQuery extends GhidraScript {
    Address A(String s) {
        s = s.trim();
        if (s.startsWith("0x") || s.startsWith("0X")) s = s.substring(2);
        return currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(Long.parseLong(s, 16));
    }
    String fn(Function f) {
        return f == null ? "?" : (f.getName() + "@" + f.getEntryPoint());
    }
    Function getFunc(Address a) {
        Function f = currentProgram.getFunctionManager().getFunctionContaining(a);
        if (f == null) f = currentProgram.getFunctionManager().getFunctionAt(a);
        return f;
    }
    void xrefs(Address a, int limit) {
        println("XREFS to " + a);
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(a);
        int n = 0;
        while (it.hasNext()) {
            Reference r = it.next();
            Function f = getFunc(r.getFromAddress());
            println("  from " + r.getFromAddress() + " in " + fn(f) + " type=" + r.getReferenceType());
            if (++n >= limit) { println("  ..."); break; }
        }
        if (n == 0) println("  (none)");
    }
    void mkfunc(Address a) {
        FunctionManager fm = currentProgram.getFunctionManager();
        if (fm.getFunctionAt(a) != null) { println("ALREADY " + fn(fm.getFunctionAt(a))); return; }
        int tx = currentProgram.startTransaction("mkfunc");
        try {
            disassemble(a);
            Function f = createFunction(a, null);
            println("MKFUNC " + fn(f));
        } catch (Exception e) { println("MKFUNC ERROR " + e); }
        finally { currentProgram.endTransaction(tx, true); }
    }
    void func(Address a) {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        println("FUNC " + f.getName() + " entry=" + f.getEntryPoint() + " body=" + f.getBody().getMinAddress() + "-" + f.getBody().getMaxAddress() + " thunk=" + f.isThunk());
        println("  signature: " + f.getPrototypeString(true, false));
        Set<Function> callers = f.getCallingFunctions(monitor);
        println("  callers (" + callers.size() + "):");
        for (Function c : callers) println("    " + fn(c));
        StringBuilder sb = new StringBuilder();
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(f.getEntryPoint());
        int n = 0;
        while (it.hasNext()) {
            Reference r = it.next();
            if (r.getReferenceType().isCall()) { sb.append(r.getFromAddress()).append(" "); if (++n >= 50) break; }
        }
        println("  call sites: " + sb.toString());
        Set<Function> callees = f.getCalledFunctions(monitor);
        List<Function> cl = new ArrayList<>(callees);
        cl.sort(Comparator.comparing(x -> x.getEntryPoint().toString()));
        println("  callees (" + cl.size() + "):");
        for (Function c : cl) println("    " + fn(c));
    }
    void callers(Address a) {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        println("CALLERS of " + fn(f));
        for (Function c : f.getCallingFunctions(monitor)) println("  " + fn(c));
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(f.getEntryPoint());
        while (it.hasNext()) {
            Reference r = it.next();
            if (r.getReferenceType().isCall()) println("  call from " + r.getFromAddress());
        }
    }
    void callees(Address a) {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        println("CALLEES of " + fn(f));
        for (Function c : f.getCalledFunctions(monitor)) println("  " + fn(c));
    }
    void decomp(Address a) throws Exception {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        DecompileResults res = d.decompileFunction(f, 90, monitor);
        if (res == null || !res.decompileCompleted()) { println("DECOMP FAILED " + fn(f)); return; }
        String c = res.getDecompiledFunction().getC();
        java.io.File dir = new java.io.File("C:/Users/Lemis/AppData/Local/Temp/opencode/decomp");
        dir.mkdirs();
        java.io.File out = new java.io.File(dir, f.getEntryPoint().toString() + ".c");
        try (java.io.PrintWriter pw = new java.io.PrintWriter(out, "UTF-8")) { pw.print(c); }
        println("WROTE " + out.getAbsolutePath() + " chars=" + c.length());
    }
    void disasm(Address a, int n) {
        println("DISASM at " + a);
        InstructionIterator it = currentProgram.getListing().getInstructions(a, true);
        int i = 0;
        while (it.hasNext() && i < n) { Instruction ins = it.next(); println("  " + ins.getAddress() + ": " + ins); i++; }
    }
    void dump(Address a, int n) {
        println("DUMP at " + a);
        Memory mem = currentProgram.getMemory();
        for (int i = 0; i < n; i += 4) {
            Address x = a.add(i);
            try { println(String.format("  +0x%02x %s: %08x", i, x, mem.getInt(x))); }
            catch (Exception e) { println("  +0x%02x <unreadable>"); break; }
        }
    }
    void vtable(Address a, int n) {
        println("VTABLE at " + a);
        Memory mem = currentProgram.getMemory();
        for (int i = 0; i < n; i++) {
            Address x = a.add(4 * i);
            long v;
            try { v = mem.getInt(x) & 0xffffffffL; } catch (Exception e) { break; }
            Address va = currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(v);
            Function f = getFunc(va);
            if (f != null) println(String.format("  [%02x] %s -> %s", i * 4, va, fn(f)));
            else println(String.format("  [%02x] %s (not code)", i * 4, va));
        }
    }
    void funcs(String pat) {
        println("FUNCS matching /" + pat + "/");
        java.util.regex.Pattern p = java.util.regex.Pattern.compile(pat, java.util.regex.Pattern.CASE_INSENSITIVE);
        for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
            if (p.matcher(f.getName()).find()) println("  " + fn(f));
        }
    }
    void rangeXrefs(String lo, String hi) {
        Address l = A(lo), h = A(hi);
        println("RANGEXREFS " + l + ".." + h);
        ReferenceIterator it = currentProgram.getReferenceManager().getReferenceIterator(l);
        while (it.hasNext()) {
            Reference r = it.next();
            Address to = r.getToAddress();
            if (to.compareTo(h) <= 0) {
                Function f = getFunc(r.getFromAddress());
                println("  " + r.getFromAddress() + " in " + fn(f) + " -> " + to);
            }
        }
    }
    public void run() throws Exception {
        String[] args = getScriptArgs();
        for (String arg : args) {
            String[] p = arg.split(":");
            try {
                switch (p[0].toLowerCase()) {
                    case "xrefs": xrefs(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 64); break;
                    case "mkfunc": mkfunc(A(p[1])); break;
                    case "func": func(A(p[1])); break;
                    case "callers": callers(A(p[1])); break;
                    case "callees": callees(A(p[1])); break;
                    case "decomp": decomp(A(p[1])); break;
                    case "disasm": disasm(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 30); break;
                    case "dump": dump(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 32); break;
                    case "vtable": vtable(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 64); break;
                    case "funcs": funcs(p[1]); break;
                    case "rangexrefs": rangeXrefs(p[1], p[2]); break;
                    default: println("unknown " + arg);
                }
            } catch (Exception e) { println("ERROR " + arg + ": " + e); }
        }
    }
}
