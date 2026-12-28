import subprocess,time
def run(c):
    t=time.perf_counter(); subprocess.run(c,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return (time.perf_counter()-t)*1000
P=[]
for f in ('script-epic-17','script-epic-18','script-epic-20'):
    for b in ('main','plain','image-main','image-plain'):
        P.append(('i',f,b,['./nphp-'+b,'-n','../comparison/%s.php'%f])); n='./%s.%s'%(b,f)
        subprocess.run(['./nphp-'+b,'compile','-n','../comparison/%s.php'%f,'-o',n],stdout=subprocess.DEVNULL,check=True); P.append(('c',f,b,[n]))
R={}
for i in range(9):
    for m,f,b,c in P: R.setdefault((m,f,b),[]).append(run(c))
for (m,f,b),v in R.items(): v.sort(); print('M',m,f,b,'%.1f %.1f'%(v[0],v[4]))
