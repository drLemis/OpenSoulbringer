import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;

public class DumpInfo extends GhidraScript {
    private void dis(long start, int count) {
        Address a = toAddr(start);
        Listing lst = currentProgram.getListing();
        Instruction ins = lst.getInstructionAt(a);
        int n = 0;
        while (ins != null && n < count) {
            println(String.format("  %08x: %-8s %s", ins.getAddress().getOffset(), ins.getMnemonicString(), ins.toString()));
            ins = ins.getNext();
            n++;
        }
    }
    public void run() throws Exception {
        FunctionManager fm = currentProgram.getFunctionManager();
        for (Function f : fm.getFunctions(true)) {
            long e = f.getEntryPoint().getOffset();
            if (e >= 0x5be000 && e <= 0x5f6000) {
                println("FUNC " + Long.toHexString(e) + " size=0x" + Long.toHexString(f.getBody().getNumAddresses()) + " " + f.getName());
            }
        }
        long[] addrs = {0x5e9540, 0x5e9790, 0x5e9d30, 0x5eb490, 0x5beb90, 0x5c4130, 0x5f0990, 0x5c9b87, 0x5c9a50, 0x5c966e, 0x5c4130, 0x5c9e00, 0x5f3fc0};
        for (long a : addrs) {
            Function f = fm.getFunctionContaining(toAddr(a));
            println("CONTAIN " + Long.toHexString(a) + " -> " + (f == null ? "null" : Long.toHexString(f.getEntryPoint().getOffset()) + " size=0x" + Long.toHexString(f.getBody().getNumAddresses()) + " " + f.getName()));
        }
        println("=== helper 0x6aa3d0 ===");
        dis(0x6aa3d0, 120);
    }
}
