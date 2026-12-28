#define _GNU_SOURCE
#include <linux/perf_event.h>
#include <sys/syscall.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <fcntl.h>
int main(int c,char**v){ int p[2]; pipe(p); pid_t k=fork(); if(!k){char b;read(p[0],&b,1); int o=open("/dev/null",1); dup2(o,1); execv(v[1],v+1); _exit(1);} 
 struct perf_event_attr a; memset(&a,0,sizeof a); a.size=sizeof a; a.type=1; a.config=0; a.sample_period=atoi(getenv("PERIOD")?getenv("PERIOD"):"50000"); a.sample_type=PERF_SAMPLE_IP; a.exclude_kernel=1; a.exclude_hv=1; a.enable_on_exec=1; a.disabled=1; a.inherit=1;
 size_t N=64; int C=sysconf(_SC_NPROCESSORS_ONLN); char*ms[64]; unsigned long long ts[64]={0}; for(int q=0;q<C;q++){ int f=syscall(SYS_perf_event_open,&a,k,q,-1,0); if(f<0){perror("open");return 1;} ms[q]=mmap(0,(N+1)*4096,PROT_READ|PROT_WRITE,MAP_SHARED,f,0); if(ms[q]==MAP_FAILED){perror("mmap");return 1;} } write(p[1],"x",1); int s; int got=0; for(;;){ if(!got){ usleep(3000); char pn[64]; sprintf(pn,"/proc/%d/maps",k); FILE*g=fopen(pn,"r"); char ln[512]; while(g&&fgets(ln,512,g)){ char*sl=strrchr(v[1],'/'); sl=sl?sl+1:v[1]; if(strstr(ln,sl)){ printf("base %s\n",strtok(ln,"-")); break; } } if(g)fclose(g); got=1; } int d=waitpid(k,&s,WNOHANG); for(int q=0;q<C;q++){ char*m=ms[q]; struct perf_event_mmap_page*h=(void*)m; unsigned long long t=ts[q]; unsigned long long e=__atomic_load_n(&h->data_head,__ATOMIC_ACQUIRE); while(t<e){ struct perf_event_header r; for(int i=0;i<8;i++)((char*)&r)[i]=m[4096+(t+i)%(N*4096)]; if(r.type==9){unsigned long long ip; for(int i=0;i<8;i++)((char*)&ip)[i]=m[4096+(t+8+i)%(N*4096)]; printf("%llx\n",ip);} t+=r.size;} h->data_tail=t; ts[q]=t; } if(d)break; usleep(1000);} }
