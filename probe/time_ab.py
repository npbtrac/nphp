# time_ab.py: epic 18 compiled, its code moved by whole pages and by lines
import subprocess,time,os
def run(c):
    t=time.perf_counter(); subprocess.run(c,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return (time.perf_counter()-t)*1000
P=[]
def add(b,f,k,s):
    n='%s.%s.%s.%d'%(b,f,k,s); e=dict(os.environ,PROBE_MASK=str(k),PROBE_SHIFT=str(s))
    subprocess.run(['./nphp-'+b,'compile','-n','../comparison/%s.php'%f,'-o',n],stdout=subprocess.DEVNULL,env=e,check=True); P.append((n,b,f,k,s))
add('main','script-epic-18',0,0)
for s in [64*i for i in (1,2,3,4,5,6,8,12,16)]+list(range(0,64,2)): add('new','script-epic-18',0,s)
R={}
for i in range(5):
    for p in P: R.setdefault(p,[]).append(run(['./'+p[0]]))
for (n,b,f,k,s),v in R.items(): print('M',f,b,k,s,'%.1f'%min(v))
