# time.py: least and middle time of each script in both modes
import subprocess,time,glob,statistics as st
def run(c):
    t=time.perf_counter(); subprocess.run(c,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return (time.perf_counter()-t)*1000
F=sorted(glob.glob('s/*.php')); B={}
for f in F:
    b='./'+f[2:-4]+'.bin'; subprocess.run(['./nphp','compile','-n',f,'-o',b],stdout=subprocess.DEVNULL); B[f]=b
R={}
for _ in range(7):
    for f in F:
        R.setdefault((f,'i'),[]).append(run(['./nphp',f])); R.setdefault((f,'c'),[]).append(run([B[f]]))
for (f,m),v in sorted(R.items()): print('T',m,f[2:-4],'%.1f %.1f'%(min(v),st.median(v)))
