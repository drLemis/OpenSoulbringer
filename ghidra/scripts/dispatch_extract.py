import capstone,struct,json,collections
p=r'E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe'
d=open(p,'rb').read()
SECS=[(0x1000,0x2b5000,0x400),(0x2b6000,0x1f12,0x2b5400),(0x2b8000,0x2fbdf00,0x2b7400),(0x3276000,0x34d90,0x2ba400),(0x32ab000,0x12000,0x2ef400),(0x32bd000,0x1d046,0x301400),(0x32db000,0x1084,0x31f400),(0x32dd000,0x3a0,0x321400),(0x32de000,0x1000,0x323000)]
def raw(va): return va-0x401000+0x400
def read(va,n):
    rva=va-0x400000
    for v,s,r in SECS:
        if v<=rva<v+s: return d[r+(rva-v):r+(rva-v)+n]
    return None
def cstr(va):
    b=read(va,200)
    if not b: return None
    s=b.split(b'\0')[0]
    if len(s)==0 or any(c<32 or c>126 for c in s): return None
    return s.decode('latin-1')
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32)
def ins_at(pc):
    for i in md.disasm(d[raw(pc):raw(pc)+16],pc): return i
    return None
def find_str_before(call_va):
    best=None
    for o in range(call_va-72,call_va-3):
        v=struct.unpack_from('<I',d,raw(o))[0]
        if (0x400000+0x3276000<=v<0x400000+0x32aad90) or (0x400000+0x2b6000<=v<0x400000+0x2b7f12):
            s=cstr(v)
            if s and len(s)>=2: best=(o,v,s)
    return best

def trace_AB(start,kind):
    pc=start; rows=[]; log=[]; guard=0
    while guard<2000:
        guard+=1
        ins=ins_at(pc)
        if ins is None: log.append(('decodefail',hex(pc))); break
        if ins.mnemonic=='ret': log.append(('ret',hex(pc))); break
        if ins.mnemonic=='call' and ins.op_str=='0x6aa3d0':
            st=find_str_before(pc)
            win=[]; q=pc+ins.size
            for _ in range(16):
                x=ins_at(q); win.append(x); q+=x.size
                if x.mnemonic=='ret': break
            k=0
            while k<len(win) and win[k].mnemonic not in ('je','jz','jne','jnz'): k+=1
            if k>=len(win): log.append(('nojump',hex(pc))); break
            j=win[k]
            argc=None
            if j.mnemonic in ('je','jz'):
                handler=int(j.op_str,16); mismatch=j.address+j.size
                # detect argc check at handler target later outside
            else:
                mismatch=int(j.op_str,16); handler=j.address+j.size
                # inline argc check in next few instructions
                for x in win[k+1:k+5]:
                    if x.mnemonic=='cmp' and x.op_str.startswith('esi, '):
                        try: argc=int(x.op_str.split(', ')[1],0)
                        except Exception: pass
                        break
                    if x.mnemonic in ('ret',): break
            rows.append(dict(group=None,compare=hex(pc),string=hex(st[1]) if st else None,name=st[2] if st else None,handler=hex(handler),next=hex(mismatch),argc=argc,kind='je' if j.mnemonic in ('je','jz') else 'jne'))
            pc=mismatch; continue
        if ins.mnemonic=='jmp':
            try: pc=int(ins.op_str,16); continue
            except Exception: pass
        pc+=ins.size
    return rows,log

def walk_to_cmp(start,maxn=120):
    seen=set(); stack=[start]
    while stack:
        pc=stack.pop(0)
        for _ in range(maxn):
            if pc in seen: break
            seen.add(pc)
            ins=ins_at(pc)
            if ins is None: break
            if ins.mnemonic=='call' and ins.op_str=='0x6aa3d0': return pc
            if ins.mnemonic=='ret': break
            if ins.mnemonic=='jmp':
                try: pc=int(ins.op_str,16); continue
                except Exception: break
            if ins.mnemonic in ('je','jz','jne','jnz'):
                tgt=int(ins.op_str,16); ft=pc+ins.size
                stack.append(ft); stack.append(tgt); break
            pc+=ins.size
    return None

def trace_G7(start):
    pc=start; rows=[]; log=[]; guard=0
    while guard<200:
        guard+=1
        ins=ins_at(pc)
        if ins is None: log.append(('decodefail',hex(pc))); break
        if ins.mnemonic=='ret': log.append(('ret',hex(pc))); break
        if not (ins.mnemonic=='call' and ins.op_str=='0x6aa3d0'):
            # check if this is end block returning 0
            nxt=walk_to_cmp(pc)
            if nxt is None: log.append(('end',hex(pc))); break
            pc=nxt; ins=ins_at(pc)
        st=find_str_before(pc)
        win=[]; q=pc+ins.size
        for _ in range(10):
            x=ins_at(q); win.append(x); q+=x.size
        k=0
        while k<len(win) and win[k].mnemonic not in ('je','jz','jne','jnz'): k+=1
        j=win[k]
        if j.mnemonic in ('je','jz'):
            handler=int(j.op_str,16); mismatch=j.address+j.size
        else:
            mismatch=int(j.op_str,16); handler=j.address+j.size
        rows.append(dict(group=None,compare=hex(pc),string=hex(st[1]) if st else None,name=st[2] if st else None,handler=hex(handler),next=hex(mismatch),argc=None,kind='je' if j.mnemonic in ('je','jz') else 'jne'))
        pc=mismatch
    return rows,log

groups=[('G6_weather_light_fx',0x5beb90,'B'),('G7_control_move',0x5c4130,'G7'),('G1_state',0x5e9540,'A'),('G2_message_fx',0x5e9790,'A'),('G3_char_profile_epi',0x5e9d30,'A'),('G4_objects_doors_dialogue',0x5eb490,'A'),('G5_camera',0x5f0990,'A')]
out={}
for name,start,kind in groups:
    if kind=='G7': rows,log=trace_G7(start)
    else: rows,log=trace_AB(start,kind)
    for r in rows: r['group']=name
    out[name]=dict(start=hex(start),rows=rows,log=log)
    print('===',name,hex(start),len(rows),'log',log[-2:])
# summary names
allrows=[]
for g in out.values(): allrows+=g['rows']
print('TOTAL ROWS',len(allrows),'UNIQUE NAMES(lower)',len(set(r['name'].lower() for r in allrows if r['name'])))
# corpus names
names=[l.strip() for l in open(r'C:\Users\Lemis\AppData\Local\Temp\opencode\cmd_names.txt',encoding='utf-8') if l.strip()]
ctrl=set(['<<','case','default','else','end','endif','endswitch','endwhile','if','rem','setup','switch','vig','while'])
actions=[n for n in names if n.lower() not in ctrl]
print('corpus actions',len(actions))
rownames=set(r['name'].lower() for r in allrows if r['name'])
mapped=[n for n in actions if n.lower() in rownames]
unmapped=[n for n in actions if n.lower() not in rownames]
print('MAPPED',len(mapped),'UNMAPPED',len(unmapped))
print('UNMAPPED:',unmapped)
print('control mapped:',[n for n in ctrl if n in rownames])
json.dump(out,open(r'C:\Users\Lemis\AppData\Local\Temp\opencode\vm-ghidra\dispatch_full.json','w'),indent=1)
