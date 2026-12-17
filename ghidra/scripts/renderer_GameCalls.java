import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.address.*;
import java.io.*;
import java.util.*;
import java.util.regex.*;

public class renderer_GameCalls extends GhidraScript {
    public void run() throws Exception {
        String[] args = getScriptArgs();
        PrintWriter pw = new PrintWriter(new FileWriter(args[0]));
        FunctionManager fm = currentProgram.getFunctionManager();
        Listing lst = currentProgram.getListing();
        Pattern movPat = Pattern.compile("^MOV (E[A-Z]{2}),(?:dword ptr )?\\[0x0?35767d4\\]$", Pattern.CASE_INSENSITIVE);
        Pattern callPat = Pattern.compile("^CALL (?:dword ptr )?\\[(E[A-Z]{2})(?: \\+ (0x[0-9a-f]+))?\\]$", Pattern.CASE_INSENSITIVE);
        Pattern movRegPat = Pattern.compile("^MOV (E[A-Z]{2}),(E[A-Z]{2})$", Pattern.CASE_INSENSITIVE);
        Pattern anyRegUse = Pattern.compile("\\b(E[A-Z]{2})\\b");
        // tally per function
        Map<String, Integer> counts = new HashMap<>();
        for (Function f : fm.getFunctions(true)) {
            if (f.isExternal() || f.isThunk()) continue;
            if (f.getEntryPoint().getOffset() < 0x401000 || f.getEntryPoint().getOffset() >= 0x6b6000) continue;
            Set<String> tracked = new HashSet<>();
            InstructionIterator it = lst.getInstructions(f.getBody(), true);
            boolean any = false;
            while (it.hasNext()) {
                Instruction ins = it.next();
                String s = ins.toString().trim().replaceAll("\\s+", " ");
                Matcher m = movPat.matcher(s);
                if (m.matches()) { tracked.add(m.group(1).toUpperCase()); continue; }
                Matcher mr = movRegPat.matcher(s);
                if (mr.matches()) {
                    String dst = mr.group(1).toUpperCase(), src = mr.group(2).toUpperCase();
                    if (tracked.contains(src)) tracked.add(dst); else tracked.remove(dst);
                    continue;
                }
                Matcher mc = callPat.matcher(s);
                if (mc.matches()) {
                    String reg = mc.group(1).toUpperCase();
                    if (tracked.contains(reg)) {
                        long off = mc.group(2) == null ? 0 : Long.decode(mc.group(2));
                        pw.println(String.format("CALLOFF %s off=0x%x at %s in %s", f.getName(), off, ins.getAddress(), f.getEntryPoint()));
                        if (!any) { any = true; }
                        continue;
                    }
                }
                // if instruction writes to a tracked reg, drop it (crude: unless MOV/MOVZX/LEA from tracked)
                if (s.startsWith("MOV ") || s.startsWith("XOR ") || s.startsWith("LEA ") || s.startsWith("POP ") || s.startsWith("AND ")) {
                    Matcher u = anyRegUse.matcher(s);
                    if (u.find()) {
                        String first = u.group(1).toUpperCase();
                        // destination is first register for these ops; if it's tracked and not a propagation, drop
                        if (tracked.contains(first)) {
                            boolean prop = (s.startsWith("MOV ") || s.startsWith("LEA ") || s.startsWith("AND ")) && tracked.contains(first);
                            if (s.startsWith("MOV E")) {
                                // already handled movRegPat; if memory load into tracked reg, invalidate
                                if (!mr.matches()) tracked.remove(first);
                            } else if (s.startsWith("XOR ") || s.startsWith("POP ")) tracked.remove(first);
                        }
                    }
                }
            }
        }
        pw.close();
        println("DONE");
    }
}
