// Phase 4.3/4.4 helper for AI and combat reverse engineering.
// Usage (headless -postScript ai_combat_Scan.java <args...>):
//   vt:<va>:<count>        resolve a function-pointer table
//   mem:<va>:<count>       dump dwords
//   func:<va>              function summary (callers/callees)
//   decomp:<va>:<outdir>   decompile function to <outdir>/<va>.c
//   dis:<va>:<count>       disassemble count instructions
//   allfuncs:<outfile>     tab-separated function inventory with strings
//@category Soulbringer
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.mem.*;
import java.io.*;
import java.util.*;

public class ai_combat_Scan extends GhidraScript {
    Address A(String s) {
        s = s.trim();
        if (s.startsWith("0x") || s.startsWith("0X")) s = s.substring(2);
        return currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(Long.parseLong(s, 16));
    }
    String fn(Function f) {
        return f == null ? "?" : (f.getName() + "@" + f.getEntryPoint());
    }
    Function getFunc(Address a) {
        FunctionManager fm = currentProgram.getFunctionManager();
        Function f = fm.getFunctionContaining(a);
        if (f == null) f = fm.getFunctionAt(a);
        return f;
    }
    void vt(Address a, int count) {
        Memory mem = currentProgram.getMemory();
        println("VTABLE " + a);
        for (int i = 0; i < count; i++) {
            Address x = a.add(4L * i);
            try {
                long v = mem.getInt(x) & 0xffffffffL;
                Address va = currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(v);
                Function f = getFunc(va);
                println(String.format("  [%03x] %08x -> %s", i * 4, v, fn(f)));
            } catch (Exception e) { println("  unreadable at " + x); break; }
        }
    }
    void memDump(Address a, int count) {
        Memory mem = currentProgram.getMemory();
        println("MEM " + a);
        for (int i = 0; i < count; i += 4) {
            Address x = a.add(i);
            try { println(String.format("  +0x%02x %08x", i, mem.getInt(x))); }
            catch (Exception e) { println("  +0x%02x <unreadable>"); break; }
        }
    }
    void func(Address a) {
        Function f = getFunc(a);
        if (f == null) { println("NOFUNC " + a); return; }
        println("FUNC " + fn(f) + " size=0x" + Long.toHexString(f.getBody().getNumAddresses()));
        Set<Function> callers = f.getCallingFunctions(monitor);
        List<String> cl = new ArrayList<>();
        for (Function c : callers) cl.add(fn(c));
        Collections.sort(cl);
        println("  callers(" + cl.size() + "): " + String.join(", ", cl));
        Set<Function> callees = f.getCalledFunctions(monitor);
        List<String> dl = new ArrayList<>();
        for (Function c : callees) dl.add(fn(c));
        Collections.sort(dl);
        println("  callees(" + dl.size() + "): " + String.join(", ", dl));
    }
    void dis(Address a, int n) {
        println("DIS " + a);
        InstructionIterator it = currentProgram.getListing().getInstructions(a, true);
        int i = 0;
        while (it.hasNext() && i < n) {
            Instruction ins = it.next();
            println("  " + ins.getAddress() + ": " + ins);
            i++;
        }
    }
    void decomp(Address a, String outDir) throws Exception {
        Function f = getFunc(a);
        if (f == null) { println("NOFUNC " + a); return; }
        DecompInterface d = new DecompInterface();
        d.openProgram(currentProgram);
        DecompileResults res = d.decompileFunction(f, 120, monitor);
        if (res == null || !res.decompileCompleted()) { println("DECOMP FAILED " + fn(f)); return; }
        String c = res.getDecompiledFunction().getC();
        File dir = new File(outDir);
        dir.mkdirs();
        File out = new File(dir, f.getEntryPoint().toString() + ".c");
        try (PrintWriter pw = new PrintWriter(out, "UTF-8")) { pw.print(c); }
        println("WROTE " + out.getAbsolutePath() + " chars=" + c.length());
    }
    void allfuncs(String outPath) throws Exception {
        PrintWriter pw = new PrintWriter(new FileWriter(outPath));
        Listing lst = currentProgram.getListing();
        FunctionManager fm = currentProgram.getFunctionManager();
        List<Function> fs = new ArrayList<>();
        for (Function f : fm.getFunctions(true)) fs.add(f);
        fs.sort(Comparator.comparing(x -> x.getEntryPoint().getOffset()));
        for (Function f : fs) {
            Set<String> strs = new LinkedHashSet<>();
            InstructionIterator it = lst.getInstructions(f.getBody(), true);
            while (it.hasNext()) {
                Instruction ins = it.next();
                for (Reference r : ins.getReferencesFrom()) {
                    Data d = lst.getDataAt(r.getToAddress());
                    if (d != null && d.hasStringValue()) {
                        String sv = (String) d.getValue();
                        if (sv.length() > 80) sv = sv.substring(0, 80);
                        strs.add(sv.replace("\n", "\\n").replace("\t", " "));
                    }
                }
            }
            Set<Function> callees = f.getCalledFunctions(monitor);
            List<String> dl = new ArrayList<>();
            for (Function c : callees) dl.add(Long.toHexString(c.getEntryPoint().getOffset()));
            Collections.sort(dl);
            pw.println(String.format("%08x\t0x%x\t%d\t%s\t%s", f.getEntryPoint().getOffset(),
                f.getBody().getNumAddresses(), f.getCallingFunctions(monitor).size(),
                String.join(";", strs), String.join(";", dl)));
        }
        pw.close();
        println("WROTE " + outPath + " functions=" + fs.size());
    }
    void mk(Address a) {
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
    void vtmk(Address a, int count, String outPath) throws Exception {
        PrintWriter pw = new PrintWriter(new FileWriter(outPath));
        Memory mem = currentProgram.getMemory();
        Listing lst = currentProgram.getListing();
        FunctionManager fm = currentProgram.getFunctionManager();
        for (int i = 0; i < count; i++) {
            Address x = a.add(4L * i);
            long v;
            try { v = mem.getInt(x) & 0xffffffffL; } catch (Exception e) { break; }
            Address va = currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(v);
            if (v < 0x1000 || va.isExternalAddress()) { pw.println(String.format("%03x\t%08x\tNONCODE", i * 4, v)); continue; }
            Function f = fm.getFunctionContaining(va);
            if (f == null) {
                int tx = currentProgram.startTransaction("mkfunc");
                try {
                    disassemble(va);
                    f = createFunction(va, null);
                } catch (Exception e) { }
                finally { currentProgram.endTransaction(tx, true); }
            }
            if (f == null) { pw.println(String.format("%03x\t%08x\tNOFUNC", i * 4, v)); continue; }
            Set<String> strs = new LinkedHashSet<>();
            List<String> calls = new ArrayList<>();
            int nins = 0;
            InstructionIterator it = lst.getInstructions(f.getBody(), true);
            while (it.hasNext()) {
                Instruction ins = it.next();
                nins++;
                for (Reference r : ins.getReferencesFrom()) {
                    Data d = lst.getDataAt(r.getToAddress());
                    if (d != null && d.hasStringValue()) {
                        String sv = (String) d.getValue();
                        if (sv.length() > 60) sv = sv.substring(0, 60);
                        strs.add(sv.replace("\n", "\\n").replace("\t", " "));
                    }
                    if (r.getReferenceType().isCall()) {
                        Function tf = fm.getFunctionAt(r.getToAddress());
                        calls.add((tf == null ? "?" : tf.getName()) + "@" + Long.toHexString(r.getToAddress().getOffset()));
                    }
                }
            }
            pw.println(String.format("%03x\t%08x\t%s\tsize=0x%x\tins=%d\tcalls=%s\tstrs=%s",
                i * 4, v, f.getName(), f.getBody().getNumAddresses(), nins,
                String.join(";", calls), String.join("|", strs)));
        }
        pw.close();
        println("WROTE " + outPath);
    }
    void funcrange(Address lo, Address hi) {
        FunctionManager fm = currentProgram.getFunctionManager();
        for (Function f : fm.getFunctions(lo, true)) {
            if (f.getEntryPoint().compareTo(hi) > 0) break;
            println(String.format("F %08x size=0x%x callers=%d %s", f.getEntryPoint().getOffset(),
                f.getBody().getNumAddresses(), f.getCallingFunctions(monitor).size(), f.getName()));
        }
    }
    public void run() throws Exception {
        String defaultOut = "C:/Users/Lemis/AppData/Local/Temp/opencode/decomp";
        for (String arg : getScriptArgs()) {
            try {
                if (arg.startsWith("allfuncs:")) { allfuncs(arg.substring(9)); continue; }
                String cmd = arg.contains(":") ? arg.substring(0, arg.indexOf(':')).toLowerCase() : arg;
                String rest = arg.contains(":") ? arg.substring(arg.indexOf(':') + 1) : "";
                if (cmd.equals("decomp")) {
                    int c = rest.indexOf(':');
                    String a = c >= 0 ? rest.substring(0, c) : rest;
                    String out = c >= 0 ? rest.substring(c + 1) : defaultOut;
                    decomp(A(a), out);
                    continue;
                }
                if (cmd.equals("funcrange")) {
                    String[] p = rest.split(":");
                    funcrange(A(p[0]), A(p[1]));
                    continue;
                }
                if (cmd.equals("vtmk")) {
                    String[] p = rest.split(":", 2);
                    int c = p[1].indexOf(':');
                    String count = c >= 0 ? p[1].substring(0, c) : p[1];
                    String out = c >= 0 ? p[1].substring(c + 1) : defaultOut;
                    vtmk(A(p[0]), Integer.parseInt(count), out);
                    continue;
                }
                String[] p = (cmd + ":" + rest).split(":", 4);
                switch (cmd) {
                    case "vt": vt(A(p[1]), Integer.parseInt(p[2])); break;
                    case "mem": memDump(A(p[1]), Integer.parseInt(p[2])); break;
                    case "func": func(A(p[1])); break;
                    case "dis": dis(A(p[1]), p.length > 2 ? Integer.parseInt(p[2]) : 30); break;
                    case "mk": mk(A(p[1])); break;
                    default: println("unknown " + arg);
                }
            } catch (Exception e) { println("ERROR " + arg + ": " + e); }
        }
    }
}
