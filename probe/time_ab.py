# time_ab.py: the builds nphp-* in turn on the whole scripts, both modes: least and middle time
import subprocess,time,glob,statistics as st,os
def run(c):
    t=time.perf_counter(); subprocess.run(c,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return (time.perf_counter()-t)*1000
F=['../comparison/%s.php'%x for x in ['script-epic-18','script-epic-20','script-epic-19','script-epic-21','script-epic-12','script-epic-34','script-overall'] if os.path.exists('../comparison/%s.php'%x)]
B=sorted(glob.glob('nphp-*')); R={}
for b in B:
    for f in F: subprocess.run(['./'+b,'compile','-n',f,'-o','%s.%s'%(b[5:],os.path.basename(f))],stdout=subprocess.DEVNULL)
for _ in range(9):
    for f in F:
        for b in B:
            n=os.path.basename(f); R.setdefault((n,'i',b),[]).append(run(['./'+b,f])); R.setdefault((n,'c',b),[]).append(run(['./%s.%s'%(b[5:],n)]))
for (f,m,b),v in sorted(R.items()): print('A',m,f[:-4],b[5:],'%.1f %.1f'%(min(v),st.median(v)))
