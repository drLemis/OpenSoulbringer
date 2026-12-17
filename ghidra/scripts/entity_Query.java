// Entity-system query helper for Phase 4.2 (Ghidra 12.2 headless).
// Usage:
//   analyzeHeadless <projdir> <proj> -process <exe> -noanalysis -scriptPath ghidra/scripts -postScript entity_Query.java <cmds...>
// Commands:
//   str:<substring>[:max]          search initialized data for case-insensitive ASCII substring; print VA and code xrefs
//   xrefs:<va>[:max]               references to address
//   callers:<va>[:max]             functions/call sites calling function containing va
//   callees:<va>                   callees of function containing va
//   func:<va>                      function entry/body and callers/callees
//   asm:<va>:<n>                   disassemble n instructions with operand string annotations
//   decomp:<va>[:outname]          decompile function containing va; write to temp/opencode/entity_decomp
//   dump:<va>:<len>                hex/ascii dump
//   findimm:<hexval>               scan .text for little-endian 4-byte immediate value
//   scan:<addrlo>:<addrhi>:<hexbytes>  scan address range for raw byte pattern
// @category Soulbringer.Entity
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.app.cmd.disassemble.DisassembleCommand;
import ghidra.app.cmd.function.CreateFunctionCmd;
import ghidra.program.model.address.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.mem.*;
import ghidra.program.model.symbol.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

public class entity_Query extends GhidraScript {
    static final String OUTDIR = "C:/Users/Lemis/AppData/Local/Temp/opencode/entity_decomp";

    Address addr(String s) {
        s = s.trim();
        if (s.startsWith("0x") || s.startsWith("0X")) s = s.substring(2);
        long v = Long.parseLong(s, 16) & 0xffffffffL;
        return currentProgram.getAddressFactory().getDefaultAddressSpace().getAddress(v);
    }

    Function funcContaining(Address a) {
        Function f = currentProgram.getFunctionManager().getFunctionContaining(a);
        if (f == null) f = currentProgram.getFunctionManager().getFunctionAt(a);
        return f;
    }

    String fn(Address a) {
        Function f = funcContaining(a);
        if (f == null) return "?";
        return f.getName() + "@" + f.getEntryPoint();
    }

    String asciiAt(Address to, int max) {
        Memory mem = currentProgram.getMemory();
        if (!mem.contains(to)) return "";
        try {
            byte[] bs = new byte[max];
            mem.getBytes(to, bs);
            StringBuilder s = new StringBuilder();
            for (int k = 0; k < bs.length && bs[k] != 0; k++) {
                int c = bs[k] & 0xff;
                if (c >= 32 && c < 127) s.append((char) c);
                else return s.length() >= 3 ? s.toString() : "";
            }
            return s.length() >= 3 ? s.toString() : "";
        } catch (Exception e) { return ""; }
    }

    String xrefSummary(Address to, int max) {
        StringBuilder sb = new StringBuilder();
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(to);
        int n = 0;
        while (it.hasNext()) {
            Reference r = it.next();
            Address from = r.getFromAddress();
            sb.append("    from ").append(from).append(" in ").append(fn(from));
            if (r.getReferenceType().isCall()) sb.append(" [call]");
            else if (r.getReferenceType().isData()) sb.append(" [data]");
            sb.append(" ").append(r.getReferenceType());
            if (!r.getToAddress().equals(to)) sb.append(" to=").append(r.getToAddress());
            String s = asciiAt(r.getToAddress(), 48);
            if (!s.isEmpty()) sb.append(" \"").append(s).append("\"");
            sb.append("\n");
            if (++n >= max) { sb.append("    ...\n"); break; }
        }
        if (n == 0) sb.append("    (none)\n");
        return sb.toString();
    }

    void cmdXrefs(String[] p) {
        Address a = addr(p[1]);
        int max = p.length > 2 ? Integer.parseInt(p[2]) : 40;
        println("XREFS to " + a + " (" + fn(a) + ") \"" + asciiAt(a, 64) + "\"");
        print(xrefSummary(a, max));
    }

    void cmdCallers(String[] p) {
        Address a = addr(p[1]);
        int max = p.length > 2 ? Integer.parseInt(p[2]) : 100;
        Function f = funcContaining(a);
        if (f == null) { println("NO FUNCTION " + a); return; }
        println("CALLERS of " + fn(a));
        int n = 0;
        ReferenceIterator it = currentProgram.getReferenceManager().getReferencesTo(f.getEntryPoint());
        while (it.hasNext()) {
            Reference r = it.next();
            if (r.getReferenceType().isCall()) {
                println("  call from " + r.getFromAddress() + " in " + fn(r.getFromAddress()));
                if (++n >= max) { println("  ..."); break; }
            }
        }
        if (n == 0) println("  (none)");
    }

    void cmdFunc(String[] p) {
        Address a = addr(p[1]);
        Function f = funcContaining(a);
        if (f == null) { println("NO FUNCTION " + a); return; }
        println("FUNC " + f.getName() + " entry=" + f.getEntryPoint()
            + " body=" + f.getBody().getMinAddress() + "-" + f.getBody().getMaxAddress());
        Set<Function> callers = f.getCallingFunctions(monitor);
        println("  callers (" + callers.size() + "):");
        for (Function c : callers) println("    " + c.getName() + "@" + c.getEntryPoint());
        List<Function> callees = new ArrayList<>(f.getCalledFunctions(monitor));
        callees.sort(Comparator.comparing(x -> x.getEntryPoint().toString()));
        println("  callees (" + callees.size() + "):");
        for (Function c : callees) println("    " + c.getName() + "@" + c.getEntryPoint());
    }

    void cmdCallees(String[] p) {
        Address a = addr(p[1]);
        Function f = funcContaining(a);
        if (f == null) { println("NO FUNCTION " + a); return; }
        println("CALLEES of " + fn(a));
        for (Function c : f.getCalledFunctions(monitor)) println("  " + fn(c.getEntryPoint()));
    }

    void cmdAsm(String[] p) throws Exception {
        Address a = addr(p[1]);
        int n = p.length > 2 ? Integer.parseInt(p[2]) : 40;
        println("ASM at " + a);
        InstructionIterator it = currentProgram.getListing().getInstructions(a, true);
        for (int i = 0; i < n && it.hasNext(); i++) {
            Instruction ins = it.next();
            StringBuilder sb = new StringBuilder();
            sb.append("  ").append(ins.getAddress()).append(": ").append(ins.toString());
            for (int j = 0; j < ins.getNumOperands(); j++) {
                Reference[] refs = ins.getOperandReferences(j);
                if (refs != null && refs.length > 0) {
                    for (Reference r : refs) {
                        sb.append("  ; op").append(j).append("->").append(r.getToAddress());
                        String s = asciiAt(r.getToAddress(), 48);
                        if (!s.isEmpty()) sb.append(" \"").append(s).append("\"");
                    }
                }
            }
            println(sb.toString());
        }
    }

    void cmdDecomp(String[] p) throws Exception {
        Address a = addr(p[1]);
        Function f = funcContaining(a);
        if (f == null) {
            if (currentProgram.getListing().getInstructionAt(a) == null) {
                new DisassembleCommand(a, null, true).applyTo(currentProgram, monitor);
            }
            if (currentProgram.getFunctionManager().getFunctionAt(a) == null) {
                new CreateFunctionCmd(a).applyTo(currentProgram, monitor);
            }
            f = currentProgram.getFunctionManager().getFunctionAt(a);
        }
        if (f == null) { println("NO FUNCTION " + a); return; }
        DecompInterface d = new DecompInterface();
        d.toggleCCode(true);
        d.toggleSyntaxTree(true);
        d.openProgram(currentProgram);
        DecompileResults res = d.decompileFunction(f, 120, monitor);
        if (res == null || !res.decompileCompleted()) {
            println("DECOMP FAILED " + fn(a) + " " + (res == null ? "" : res.getErrorMessage()));
            return;
        }
        String c = res.getDecompiledFunction().getC();
        File dir = new File(OUTDIR);
        dir.mkdirs();
        String name = p.length > 2 ? p[2] : String.format("%08x", f.getEntryPoint().getOffset());
        File out = new File(dir, name + ".c");
        try (PrintWriter pw = new PrintWriter(new OutputStreamWriter(new FileOutputStream(out), StandardCharsets.UTF_8))) {
            pw.print(c);
        }
        println("WROTE " + out.getAbsolutePath() + " chars=" + c.length() + " func=" + fn(a));
    }

    void cmdDump(String[] p) throws Exception {
        Address a = addr(p[1]);
        int len = p.length > 2 ? Integer.parseInt(p[2]) : 64;
        Memory mem = currentProgram.getMemory();
        StringBuilder hex = new StringBuilder(), asc = new StringBuilder();
        for (int i = 0; i < len; i++) {
            byte b = 0;
            try { b = mem.getByte(a.add(i)); } catch (Exception e) { break; }
            hex.append(String.format("%02x ", b & 0xff));
            asc.append(b >= 32 && b < 127 ? (char) b : '.');
            if ((i + 1) % 16 == 0) {
                println(String.format("%08x  %-48s  %s", a.getOffset() + (i - 15), hex, asc));
                hex.setLength(0); asc.setLength(0);
            }
        }
        if (hex.length() > 0) println(String.format("%08x  %-48s  %s", a.getOffset() - (hex.length() / 3), hex, asc));
    }

    void cmdStr(String[] p) {
        String needle = p[1];
        int max = p.length > 2 ? Integer.parseInt(p[2]) : 40;
        byte[] nb = needle.getBytes(StandardCharsets.ISO_8859_1);
        byte[] lower = new byte[nb.length];
        for (int i = 0; i < nb.length; i++) lower[i] = (byte) Character.toLowerCase((char) (nb[i] & 0xff));
        println("STR search /\"" + needle + "\"/ max=" + max);
        int hits = 0;
        for (MemoryBlock mb : currentProgram.getMemory().getBlocks()) {
            if (!mb.isInitialized() || !mb.isLoaded() || !mb.isRead()) continue;
            String n = mb.getName();
            if (n.startsWith(".text")) continue;
            Address start = mb.getStart();
            long size = mb.getSize();
            long pos = 0;
            int overlap = nb.length - 1;
            byte[] prev = new byte[0];
            while (pos < size) {
                int chunk = (int) Math.min(0x100000, size - pos);
                byte[] cur = new byte[prev.length + chunk];
                System.arraycopy(prev, 0, cur, 0, prev.length);
                try { mb.getBytes(start.add(pos), cur, prev.length, chunk); } catch (Exception e) { break; }
                Address base = start.add(pos - prev.length);
                for (int i = 0; i + nb.length <= cur.length; i++) {
                    boolean ok = true;
                    for (int j = 0; j < nb.length; j++) {
                        int c = cur[i + j] & 0xff;
                        if (c >= 65 && c <= 90) c += 32;
                        if (c != (lower[j] & 0xff)) { ok = false; break; }
                    }
                    if (ok) {
                        Address hit = base.add(i);
                        boolean pre = true, post = true;
                        if (i > 0) {
                            int pc = cur[i - 1] & 0xff;
                            pre = !((pc >= 65 && pc <= 90) || (pc >= 97 && pc <= 122) || (pc >= 48 && pc <= 57) || pc == 95);
                        }
                        int epos = i + nb.length;
                        if (epos < cur.length) {
                            int nc = cur[epos] & 0xff;
                            post = !((nc >= 65 && nc <= 90) || (nc >= 97 && nc <= 122) || (nc >= 48 && nc <= 57) || nc == 95);
                        }
                        if (!pre || !post) continue;
                        String xs = xrefSummary(hit, 16).replace("\n", " | ");
                        println("HIT " + hit + " in " + n + " : " + xs);
                        if (++hits >= max) { println("... limit"); return; }
                    }
                }
                int keep = (int) Math.min(overlap, cur.length);
                prev = Arrays.copyOfRange(cur, cur.length - keep, cur.length);
                pos += chunk;
            }
        }
        if (hits == 0) println("  (no hits)");
    }

    void cmdFindImm(String[] p) throws Exception {
        long val = Long.parseLong(p[1].replace("0x", ""), 16);
        Address start = currentProgram.getMemory().getBlock(".text").getStart();
        long sz = currentProgram.getMemory().getBlock(".text").getSize();
        byte[] b = new byte[1 << 20];
        int hits = 0;
        for (long pos = 0; pos < sz; pos += b.length) {
            int n = (int) Math.min(b.length, sz - pos);
            currentProgram.getMemory().getBlock(".text").getBytes(start.add(pos), b, 0, n);
            for (int i = 0; i + 4 <= n; i++) {
                int v = (b[i] & 0xff) | ((b[i + 1] & 0xff) << 8) | ((b[i + 2] & 0xff) << 16) | ((b[i + 3] & 0xff) << 24);
                if ((v & 0xffffffffL) == (val & 0xffffffffL)) {
                    Address at = start.add(pos + i);
                    println("IMM " + at + " in " + fn(at));
                    if (++hits >= 300) { println("... limit"); return; }
                }
            }
        }
        if (hits == 0) println("  (no immediate hits)");
    }

    void cmdScan(String[] p) throws Exception {
        Address lo = addr(p[1]), hi = addr(p[2]);
        String hx = p[3].replace(" ", "");
        byte[] pat = new byte[hx.length() / 2];
        for (int i = 0; i < pat.length; i++) pat[i] = (byte) Integer.parseInt(hx.substring(2 * i, 2 * i + 2), 16);
        Memory mem = currentProgram.getMemory();
        int hits = 0;
        for (Address a = lo; a.compareTo(hi) < 0; a = a.add(1)) {
            boolean ok = true;
            try {
                for (int i = 0; i < pat.length; i++) if (mem.getByte(a.add(i)) != pat[i]) { ok = false; break; }
            } catch (Exception e) { break; }
            if (ok) {
                println("SCAN " + a + " in " + fn(a) + " : " + xrefSummary(a, 6).replace("\n", " | "));
                if (++hits >= 200) { println("... limit"); return; }
            }
        }
        if (hits == 0) println("  (no hits)");
    }

    public void run() throws Exception {
        for (String arg : getScriptArgs()) {
            String[] p = arg.split(":", -1);
            try {
                switch (p[0].toLowerCase()) {
                    case "str": cmdStr(p); break;
                    case "xrefs": cmdXrefs(p); break;
                    case "callers": cmdCallers(p); break;
                    case "func": cmdFunc(p); break;
                    case "callees": cmdCallees(p); break;
                    case "asm": cmdAsm(p); break;
                    case "decomp": cmdDecomp(p); break;
                    case "dump": cmdDump(p); break;
                    case "findimm": cmdFindImm(p); break;
                    case "scan": cmdScan(p); break;
                    default: println("unknown " + arg);
                }
            } catch (Throwable t) {
                println("ERROR " + arg + ": " + t);
            }
        }
    }
}
