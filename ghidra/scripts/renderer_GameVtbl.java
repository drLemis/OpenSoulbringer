import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.symbol.*;
import ghidra.program.model.address.*;
import java.io.*;
import java.util.*;
import java.util.regex.*;

public class renderer_GameVtbl extends GhidraScript {
    public void run() throws Exception {
        String[] args = getScriptArgs();
        PrintWriter pw = new PrintWriter(new FileWriter(args[0]));
        FunctionManager fm = currentProgram.getFunctionManager();
        Listing lst = currentProgram.getListing();
        ReferenceManager rm = currentProgram.getReferenceManager();
        Set<Long> funcs = new HashSet<>();
        for (Reference r : rm.getReferencesTo(toAddr(0x35767d4L))) {
            Function f = fm.getFunctionContaining(r.getFromAddress());
            if (f != null) funcs.add(f.getEntryPoint().getOffset());
        }
        Pattern callPat = Pattern.compile("^CALL (?:dword ptr )?\\[(E[A-Z]{2})(?: \\+ (0x[0-9a-f]+))?\\]$", Pattern.CASE_INSENSITIVE);
        for (long fa : funcs) {
            Function f = fm.getFunctionAt(toAddr(fa));
            if (f == null) continue;
            InstructionIterator it = lst.getInstructions(f.getBody(), true);
            while (it.hasNext()) {
                Instruction ins = it.next();
                String s = ins.toString().trim().replaceAll("\\s+", " ");
                if (!s.startsWith("CALL ")) continue;
                Matcher m = callPat.matcher(s);
                if (m.matches()) {
                    long off = m.group(2) == null ? 0 : Long.decode(m.group(2));
                    pw.println(String.format("CALLMEM %s %s off=0x%x txt=%s", f.getName(), ins.getAddress(), off, s));
                }
            }
        }
        pw.close();
        println("DONE funcs=" + funcs.size());
    }
}
