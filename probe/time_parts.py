# time_parts.py <nphp> [work folder]: each part of epic 18 alone and the whole script, compiled: least time
import subprocess,time,glob,os,sys
def run(c):
    t=time.perf_counter(); subprocess.run(c,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); return (time.perf_counter()-t)*1000
n=sys.argv[1]; w=sys.argv[2] if len(sys.argv)>2 else '.'; C=os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','comparison')
F=sorted(glob.glob(C+'/parts-epic-18/*.php'))+[C+'/script-epic-18.php']+sorted(glob.glob(w+'/x-*.php')); R={}
for f in F: subprocess.run([n,'compile','-n',f,'-o',w+'/q.'+os.path.basename(f)],stdout=subprocess.DEVNULL,check=True)
for _ in range(9):
    for f in F: R.setdefault(f,[]).append(run([w+'/q.'+os.path.basename(f)]))
for f,v in R.items(): print('P',os.path.basename(f)[:-4],'%.1f'%min(v))
