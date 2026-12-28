# hist.py <label> <runs> <program> [args]: samples by address with the instruction
import subprocess,sys,collections,re,struct,tempfile
label,runs=sys.argv[1],int(sys.argv[2]); cmd=sys.argv[3:]; p=cmd[0]
d=open(p,'rb').read(); kind,=struct.unpack_from('<H',d,16); ph,=struct.unpack_from('<Q',d,32); k,=struct.unpack_from('<H',d,56)
c=collections.Counter()
for _ in range(runs):
    o=subprocess.run(['./smp']+cmd,capture_output=True,text=True).stdout.split(); b=0
    if 'base' in o: i=o.index('base'); b=int(o[i+1],16) if kind==3 else 0; del o[i:i+2]
    c.update(int(x,16)-b for x in o)
n=sum(c.values()); print('HIST',label,n)
text={}
def read(out,fn='?',base=0):
    for l in out.split('\n'):
        h=re.match(r'^([0-9a-f]+) <(.*)>:',l)
        if h: fn=h[2]; base=int(h[1],16); continue
        m=re.match(r'\s*([0-9a-f]+):\s+(.*)',l)
        if m: text[int(m[1],16)]=(fn[-60:].replace(' ','_'),int(m[1],16)-base,re.sub(r'\s+',' ',m[2])[:70])
D=['objdump','-C','--no-show-raw-insn','-M','intel']
if kind==3: read(subprocess.run(D+['-d',p],capture_output=True,text=True).stdout)
else:
    for i in range(k):
        t,fl,of,va,pa,fs,ms,al=struct.unpack_from('<IIQQQQQQ',d,ph+56*i)
        if t==1 and fl&1:
            with tempfile.NamedTemporaryFile() as f:
                f.write(d[of:of+fs]); f.flush(); read(subprocess.run(D+['-D','-b','binary','-m','i386:x86-64','--adjust-vma=%d'%va,f.name],capture_output=True,text=True).stdout,'seg%x'%va,va)
for a,q in c.most_common(1200):
    t=text.get(a,('?',0,'')); print('S',label,'%x'%a,q,t[0],'+%x'%t[1],t[2])
