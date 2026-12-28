# ways.py: the same programs run as they were downloaded, from a file written through a mapping, and in a container
import subprocess,time,os
q=dict(stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
subprocess.run('docker run -d --rm --name box -v "$PWD/..:/work" -w /work/probe ubuntu:24.04 sleep 3000',shell=True,check=True,stdout=subprocess.DEVNULL)
for w in ('','docker exec box '): print('SSB',repr(w),subprocess.run(w+'grep -i -E "Speculation|Seccomp|THP" /proc/self/status',shell=True,capture_output=True,text=True).stdout.split())
def text(c): return float(subprocess.run(c,capture_output=True,text=True).stderr.strip().split('\n')[-1])*1000
def host(c): return text(['bash','-c','TIMEFORMAT=%R; time '+c+' >/dev/null 2>&1'])
def box(c): return text(['docker','exec','box','bash','-c','TIMEFORMAT=%R; time '+c+' >/dev/null 2>&1'])
P=[]
for b in ('main','plain','split'):
    subprocess.run(['python3','mapcopy.py','nphp-'+b,'map-'+b,'1'],check=True)
    subprocess.run(['python3','mapcopy.py','nphp-'+b,'mbp-'+b,'2'],check=True)
    for f in ('script-epic-18','script-epic-21','script-epic-20'):
        s=' -n ../comparison/%s.php'%f
        P+=[('i',f,b,'file',host,'./nphp-'+b+s),('i',f,b,'map',host,'./map-'+b+s),('i',f,b,'map2',host,'./mbp-'+b+s),('i',f,b,'box',box,'./nphp-'+b+s),('i',f,b,'boxmap',box,'./map-'+b+s)]
        if b!='split':
            n='%s.%s'%(b,f); subprocess.run(['./nphp-'+b,'compile','-n','../comparison/%s.php'%f,'-o',n],check=True,**q); subprocess.run(['python3','mapcopy.py',n,'m'+n,'1'],check=True)
            P+=[('c',f,b,'file',host,'./'+n),('c',f,b,'map',host,'./m'+n),('c',f,b,'box',box,'./'+n)]
R={}
for i in range(7):
    for p in P: R.setdefault(p[:4],[]).append(p[4](p[5]))
for k,v in R.items(): v.sort(); print('W',*k,'%.0f %.0f'%(v[0],v[3]))
