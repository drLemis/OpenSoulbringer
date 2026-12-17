// Text/UI research query helper for Phase 5.1.
//@category Soulbringer
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.mem.*;
import ghidra.program.model.data.*;
import java.util.*;

public class text_ui_Query extends GhidraScript {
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
    String cstr(Address a, int max) {
        try {
            Memory m = currentProgram.getMemory();
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < max; i++) {
                byte b = m.getByte(a.add(i));
                if (b == 0) break;
                char c = (char) (b & 0xff);
                if (c < 0x20 || c > 0x7e) { sb.append('.'); } else sb.append(c);
            }
            return sb.toString();
        } catch (Exception e) { return "<bad>"; }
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
    void func(Address a) {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        println("FUNC " + f.getName() + " entry=" + f.getEntryPoint() + " body=" + f.getBody().getMinAddress() + "-" + f.getBody().getMaxAddress() + " thunk=" + f.isThunk());
        println("  signature: " + f.getPrototypeString(true, false));
        Set<Function> callers = f.getCallingFunctions(monitor);
        println("  callers (" + callers.size() + "):");
        for (Function c : callers) println("    " + fn(c));
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(f.getEntryPoint());
        StringBuilder sb = new StringBuilder();
        int n = 0;
        while (it.hasNext()) {
            Reference r = it.next();
            if (r.getReferenceType().isCall()) { sb.append(r.getFromAddress()).append(" "); if (++n >= 100) break; }
        }
        println("  call sites: " + sb.toString());
        Set<Function> callees = f.getCalledFunctions(monitor);
        List<Function> cl = new ArrayList<>(callees);
        cl.sort(Comparator.comparing(x -> x.getEntryPoint().toString()));
        println("  callees (" + cl.size() + "):");
        for (Function c : cl) println("    " + fn(c));
    }
    void decomp(Address a) throws Exception {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        DecompileResults res = d.decompileFunction(f, 90, monitor);
        if (res == null || !res.decompileCompleted()) { println("DECOMP FAILED " + fn(f)); return; }
        String c = res.getDecompiledFunction().getC();
        java.io.File dir = new java.io.File("C:/Users/Lemis/AppData/Local/Temp/opencode/decomp_textui");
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
            try {
                int v = mem.getInt(x);
                Address p = currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(v & 0xffffffffL);
                String s = "";
                if (v >= 0x400000 && v < 0x800000) s = "  ; " + cstr(p, 80);
                println(String.format("  +0x%02x %s: %08x%s", i, x, v, s));
            } catch (Exception e) { println("  +0x%02x <unreadable>"); break; }
        }
    }
    void str(Address a, int n) {
        String s = cstr(a, n);
        println("STR " + a + ": \"" + s + "\"");
        xrefs(a, 40);
    }
    void funcs(String pat) {
        println("FUNCS matching /" + pat + "/");
        java.util.regex.Pattern p = java.util.regex.Pattern.compile(pat, java.util.regex.Pattern.CASE_INSENSITIVE);
        for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
            if (p.matcher(f.getName()).find()) println("  " + fn(f));
        }
    }
    void search(String needle) {
        println("SEARCH memory for \"" + needle + "\"");
        Memory mem = currentProgram.getMemory();
        try {
            AddressSet as = new AddressSet();
            for (MemoryBlock b : mem.getBlocks()) { if (b.isInitialized() && !b.isExecute()) as.add(b.getStart(), b.getEnd()); }
            byte[] pat = needle.getBytes("ISO-8859-1");
            Address cur = as.getMinAddress();
            while (cur != null && cur.compareTo(as.getMaxAddress()) <= 0) {
                Address found = mem.findBytes(cur, as.getMaxAddress(), pat, null, true, monitor);
                if (found == null) break;
                println("  " + found + ": " + cstr(found, 100));
                cur = found.add(1);
            }
        } catch (Exception e) { println("SEARCH ERROR " + e); }
    }
    void strAt(Address a) {
        // print string if the VA is in data; also dump nearby strings
        println("STRAT " + a + ": \"" + cstr(a, 200) + "\"");
    }
    public void run() throws Exception {
        String[] args = getScriptArgs();
        for (String arg : args) {
            String[] p = arg.split(":");
            try {
                switch (p[0].toLowerCase()) {
                    case "xrefs": xrefs(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 64); break;
                    case "func": func(A(p[1])); break;
                    case "decomp": decomp(A(p[1])); break;
                    case "disasm": disasm(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 30); break;
                    case "dump": dump(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 32); break;
                    case "str": str(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 120); break;
                    case "funcs": funcs(p[1]); break;
                    case "search": search(p[1]); break;
                    case "strs": for (int i = 1; i < p.length; i++) strAt(A(p[i])); break;
                    default: println("unknown " + arg);
                }
            } catch (Exception e) { println("ERROR " + arg + ": " + e); }
        }
    }
}
