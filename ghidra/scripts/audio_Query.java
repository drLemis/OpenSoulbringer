// Ghidra headless query helper for Phase 5.3 audio/cutscene/performance survey.
//@category Soulbringer
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.mem.*;
import java.io.*;
import java.util.*;

public class audio_Query extends GhidraScript {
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
    void xrefs(Address a) {
        println("XREFS to " + a);
        int n = 0;
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(a);
        while (it.hasNext()) {
            Reference r = it.next();
            println("  from " + r.getFromAddress() + " in " + fn(getFunc(r.getFromAddress())) + " type=" + r.getReferenceType());
            n++;
        }
        if (n == 0) println("  (none)");
    }
    void ptrs(Address target) {
        println("RAW PTRS to " + target);
        Memory mem = currentProgram.getMemory();
        byte[] pat = new byte[4];
        int v = (int) target.getOffset();
        pat[0] = (byte)(v & 0xff); pat[1] = (byte)((v >> 8) & 0xff);
        pat[2] = (byte)((v >> 16) & 0xff); pat[3] = (byte)((v >> 24) & 0xff);
        for (MemoryBlock b : mem.getBlocks()) {
            if (!b.isInitialized()) continue;
            Address cur = b.getStart();
            while (cur != null && cur.compareTo(b.getEnd()) < 0) {
                Address hit = mem.findBytes(cur, b.getEnd(), pat, null, true, monitor);
                if (hit == null) break;
                println("  at " + hit + " in " + fn(getFunc(hit)));
                xrefs(hit);
                cur = hit.add(1);
            }
        }
    }
    void strings(String regex) {
        println("STRINGS /" + regex + "/");
        java.util.regex.Pattern p = java.util.regex.Pattern.compile(regex, java.util.regex.Pattern.CASE_INSENSITIVE);
        DataIterator it = currentProgram.getListing().getDefinedData(true);
        while (it.hasNext()) {
            Data d = it.next();
            if (d.hasStringValue()) {
                String s = d.getValue().toString();
                if (p.matcher(s).find()) println("  " + d.getAddress() + " " + s);
            }
        }
    }
    void decomp(Address a) throws Exception {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        DecompileResults res = d.decompileFunction(f, 120, monitor);
        if (res == null || !res.decompileCompleted()) { println("DECOMP FAILED " + fn(f)); return; }
        String c = res.getDecompiledFunction().getC();
        File dir = new File("C:/Users/Lemis/AppData/Local/Temp/opencode/audio_decomp");
        dir.mkdirs();
        File out = new File(dir, f.getEntryPoint().toString() + ".c");
        try (PrintWriter pw = new PrintWriter(out, "UTF-8")) { pw.print(c); }
        println("WROTE " + out.getAbsolutePath() + " chars=" + c.length() + " " + fn(f));
    }
    void disasm(Address a, int n) {
        println("DISASM at " + a);
        InstructionIterator it = currentProgram.getListing().getInstructions(a, true);
        int i = 0;
        while (it.hasNext() && i < n) { Instruction ins = it.next(); println("  " + ins.getAddress() + ": " + ins); i++; }
    }
    void func(Address a) {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        println("FUNC " + f.getName() + " entry=" + f.getEntryPoint() + " body=" + f.getBody().getMinAddress() + "-" + f.getBody().getMaxAddress());
        println("  signature: " + f.getPrototypeString(true, false));
        Set<Function> callers = f.getCallingFunctions(monitor);
        for (Function c : callers) println("  caller " + fn(c));
        Set<Function> callees = f.getCalledFunctions(monitor);
        List<Function> cl = new ArrayList<>(callees);
        cl.sort(Comparator.comparing(x -> x.getEntryPoint().toString()));
        for (Function c : cl) println("  callee " + fn(c));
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
    void callers(Address a) {
        Function f = getFunc(a);
        if (f == null) { println("NO FUNCTION at " + a); return; }
        println("CALLERS of " + fn(f));
        for (Function c : f.getCallingFunctions(monitor)) println("  " + fn(c));
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(f.getEntryPoint());
        while (it.hasNext()) {
            Reference r = it.next();
            if (r.getReferenceType().isCall()) println("  call from " + r.getFromAddress() + " in " + fn(getFunc(r.getFromAddress())));
        }
    }
    public void run() throws Exception {
        String[] args = getScriptArgs();
        for (String arg : args) {
            String[] p = arg.split(":", 3);
            try {
                switch (p[0].toLowerCase()) {
                    case "xrefs": xrefs(A(p[1])); break;
                    case "ptrs": ptrs(A(p[1])); break;
                    case "strings": strings(p[1]); break;
                    case "decomp": decomp(A(p[1])); break;
                    case "disasm": disasm(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 40); break;
                    case "func": func(A(p[1])); break;
                    case "mkfunc": mkfunc(A(p[1])); break;
                    case "callers": callers(A(p[1])); break;
                    default: println("unknown " + arg);
                }
            } catch (Exception e) { println("ERROR " + arg + ": " + e); }
        }
    }
}
