# time_ab.py: the builds in turn on the whole scripts, interpreted and compiled
import subprocess,time
def run(c):
    t=time.perf_counter(); subprocess.run(c,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return (time.perf_counter()-t)*1000
B=['main','plain','split']; F=['script-epic-%d'%n for n in (12,17,18,19,20,21,34)]+['script-overall']
P=[]
for f in F:
    for b in B:
        P.append(('i',f,b,['./nphp-'+b,'-n','../comparison/%s.php'%f]))
        if b!='split':
            n='./%s.%s'%(b,f); subprocess.run(['./nphp-'+b,'compile','-n','../comparison/%s.php'%f,'-o',n],stdout=subprocess.DEVNULL,check=True); P.append(('c',f,b,[n]))
R={}
for i in range(7):
    for m,f,b,c in P: R.setdefault((m,f,b),[]).append(run(c))
for (m,f,b),v in R.items(): v.sort(); print('M',m,f,b,'%.1f %.1f'%(v[0],v[3]))
