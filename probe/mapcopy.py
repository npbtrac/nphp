# mapcopy.py <from> <to>: writes a file as a linker does, through a mapping, page by page in no order
import sys,mmap,random,os
d=open(sys.argv[1],'rb').read(); f=open(sys.argv[2],'w+b'); f.truncate(len(d)); m=mmap.mmap(f.fileno(),len(d))
p=list(range(0,len(d),4096)); random.Random(int(sys.argv[3])).shuffle(p)
for o in p: m[o:o+4096]=d[o:o+4096]
m.flush(); m.close(); f.close(); os.chmod(sys.argv[2],0o755)
