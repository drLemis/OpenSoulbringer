import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import java.util.*;

public class FindWalker extends GhidraScript {
    public void run() throws Exception {
        FunctionManager fm = currentProgram.getFunctionManager();
        Listing lst = currentProgram.getListing();
        int found = 0;
        for (Function f : fm.getFunctions(true)) {
            Instruction ins = lst.getInstructionAt(f.getEntryPoint());
            if (ins == null) continue;
            ArrayList<String> hist = new ArrayList<>();
            int n = 0;
            while (ins != null && f.getBody().contains(ins.getAddress())) {
                String s = String.format("%08x %s %s", ins.getAddress().getOffset(), ins.getMnemonicString(), ins.toString());
                if (ins.getMnemonicString().equalsIgnoreCase("CALL")) {
                    String op = ins.getDefaultOperandRepresentation(0);
                    boolean direct = op.startsWith("0x") || op.matches("^[0-9a-fA-F]+$");
                    if (!direct) {
                        String h = String.join(" ; ", hist);
                        if (h.contains("0x20]") || h.contains("0x20,") || h.contains("+ 0x20")) {
                            println("WALKER? in FUNC " + Long.toHexString(f.getEntryPoint().getOffset()) + " at " + s);
                            for (String x : hist) println("   " + x);
                            println("   " + s);
                            found++;
                        }
                    }
                }
                hist.add(s);
                if (hist.size() > 16) hist.remove(0);
                ins = ins.getNext();
                n++;
            }
        }
        println("FOUND " + found);
        // functions referencing global 0x21f9b68 that contain a call through [reg+0x20]
        println("=== refs to 21f9b68 in 0x5c-0x60 region");
        for (Function f : fm.getFunctions(true)) {
            long e = f.getEntryPoint().getOffset();
            if (e < 0x5c0000 || e > 0x600000) continue;
            Instruction ins = lst.getInstructionAt(f.getEntryPoint());
            while (ins != null && f.getBody().contains(ins.getAddress())) {
                if (ins.toString().contains("0x21f9b68")) {
                    println("REF21f9b68 " + Long.toHexString(e) + " at " + ins.getAddress() + " " + ins);
                }
                ins = ins.getNext();
            }
        }
    }
}
