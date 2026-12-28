# time_ab.py: the programs of one build by what they share (mask) and how far their code is moved (lines), in turn
import subprocess,time,statistics as st,os
def run(c):
    t=time.perf_counter(); subprocess.run(c,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return (time.perf_counter()-t)*1000
P=[]
def add(b,f,k,s):
    n='%s.%s.%s.%d'%(b,f,k,s); e=dict(os.environ,PROBE_MASK=str(k),PROBE_SHIFT=str(s))
    subprocess.run(['./nphp-'+b,'compile','-n','../comparison/%s.php'%f,'-o',n],stdout=subprocess.DEVNULL,env=e,check=True); P.append((n,b,f,k,s))
add('main','script-epic-18',0,0)
for k in (0,1,2,4,3,7):
    for s in (0,7,18,29,45): add('new','script-epic-18',k,s)
for f in ('script-epic-17','script-epic-21','script-overall'):
    add('main',f,0,0)
    for k in (0,1,3,7):
        for s in (0,18,45): add('new',f,k,s)
R={}
for i in range(7):
    for p in P:
        if i<4 or '18' in p[0]: R.setdefault(p,[]).append(run(['./'+p[0]]))
for (n,b,f,k,s),v in R.items(): print('M',f,b,k,s,'%.1f'%min(v))
