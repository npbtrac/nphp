#define _GNU_SOURCE
#include <linux/perf_event.h>
#include <sys/syscall.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <fcntl.h>
#include <errno.h>
int main(int c,char**v){ struct{const char*n;unsigned t;unsigned long long cfg;}e[]={{"cycles",0,0},{"instr",0,1},{"br-miss",0,5},{"clock",1,0},{"stfwd",4,0x0203},{"clears",4,0x01c3}};
 int n=6,fd[6]; int p[2]; pipe(p); pid_t k=fork(); if(!k){char b;read(p[0],&b,1); int o=open("/dev/null",1); dup2(o,1); execv(v[1],v+1); _exit(1);} 
 for(int i=0;i<n;i++){struct perf_event_attr a; memset(&a,0,sizeof a); a.size=sizeof a; a.type=e[i].t; a.config=e[i].cfg; a.exclude_kernel=1; a.exclude_hv=1; a.inherit=1; a.enable_on_exec=1; a.disabled=1; fd[i]=syscall(SYS_perf_event_open,&a,k,-1,-1,0); if(fd[i]<0) fprintf(stderr,"%s: %s\n",e[i].n,strerror(errno));}
 write(p[1],"x",1); int s; waitpid(k,&s,0); for(int i=0;i<n;i++) if(fd[i]>=0){unsigned long long x=0; read(fd[i],&x,8); printf("%s=%.1f ",e[i].n,x/1e6);} puts("(per turn)"); }
