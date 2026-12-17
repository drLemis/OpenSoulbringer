import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import ghidra.app.cmd.disassemble.DisassembleCommand;
import ghidra.app.cmd.function.CreateFunctionCmd;

public class VerifyGroups extends GhidraScript {
    public void run() throws Exception {
        long[] groups = {0x5beb90, 0x5c4130, 0x5e9540, 0x5e9790, 0x5e9d30, 0x5eb490, 0x5f0990};
        Listing lst = currentProgram.getListing();
        for (long g : groups) {
            Address a = toAddr(g);
            if (lst.getInstructionAt(a) == null) {
                new DisassembleCommand(a, null, true).applyTo(currentProgram, monitor);
            }
            Function f = getFunctionAt(a);
            if (f == null) {
                CreateFunctionCmd cmd = new CreateFunctionCmd(a);
                cmd.applyTo(currentProgram, monitor);
                f = getFunctionAt(a);
            }
            println("GROUP " + Long.toHexString(g) + " func=" + (f != null) + (f != null ? " size=0x" + Long.toHexString(f.getBody().getNumAddresses()) : ""));
            if (f != null) {
                int cmps = 0;
                Instruction ins = lst.getInstructionAt(f.getEntryPoint());
                while (ins != null && f.getBody().contains(ins.getAddress())) {
                    if (ins.getMnemonicString().equalsIgnoreCase("CALL") && ins.getDefaultOperandRepresentation(0).equals("0x6aa3d0")) cmps++;
                    ins = ins.getNext();
                }
                println("  cmps-to-helper=" + cmps);
            }
        }
        // spot checks
        long[] checks = {0x5e9569, 0x5e95d2, 0x5eb722, 0x5eb722+0x20, 0x5bebab, 0x5c4192, 0x5c41d8, 0x5c9b87, 0x619243, 0x61928f, 0x61954c};
        for (long c : checks) {
            Instruction ins = lst.getInstructionAt(toAddr(c));
            println("CHECK " + Long.toHexString(c) + " -> " + (ins == null ? "null" : ins.toString()));
            if (ins != null) {
                Instruction q = ins.getNext();
                for (int i = 0; i < 8 && q != null; i++) {
                    println("   next " + q.getAddress() + ": " + q.toString());
                    q = q.getNext();
                }
            }
        }
    }
}
