// Code of many sizes run round and round: ns for each 1,000 instructions, by the bytes of code, the length of an instruction and how the chunks fall on the cache's sets.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
static double now(){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1e9+t.tv_nsec;}
static int emit(unsigned char*p,int len,int k){ // one independent instruction of len bytes on eax,ecx,edx,esi,edi,r8..r11
 int r=(int[]){0,1,2,6,7}[k%5];
 if(len==3){p[0]=0x48;p[1]=0x8d;p[2]=0x00|(r<<3)|r; if((r&7)==5||(r&7)==4)p[2]=0xc0; return 3;} // lea r,[r]
 if(len==4){p[0]=0x48;p[1]=0x8d;p[2]=0x40|(r<<3)|r;p[3]=1;return 4;} // lea r,[r+1]
 if(len==5){p[0]=0xb8|r;memset(p+1,1,4);return 5;} // mov r32,imm32
 p[0]=0x48;p[1]=0x8d;p[2]=0x80|(r<<3)|r;memset(p+3,1,4);return 7;} // lea r,[r+imm32]
int main(){ size_t N=8<<20; unsigned char*m=mmap(0,N,7,MAP_PRIVATE|MAP_ANONYMOUS,-1,0);
 int lens[]={3,4,5,7}, kb[]={8,16,20,24,28,32,36,40,48,64,96};
 for(int way=0;way<2;way++) for(int L=0;L<4;L++){ int len=lens[L]; printf("M %s len %d:",way?"half of the sets":"even",len);
  for(int z=0;z<11;z++){ int lines=kb[z]*16, per=2; int chunks=lines/per; memset(m,0xcc,N); long ins=0; unsigned char*first=0,*fix=0;
   for(int c=0;c<chunks;c++){ size_t off=way? (size_t)(c/16)*4096+(c%16)*per*64 : (size_t)c*per*64; unsigned char*p=m+off,*e=p+per*64-5; if(fix){*(int*)(fix+1)=(int)(p-(fix+5));} else first=p; int k=0; while(p+len<=e){p+=emit(p,len,k++);ins++;} fix=p;p[0]=0xe9;ins++; }
   // the last: dec rbx; jnz first; ret in its own place
   unsigned char*t=m+N-4096; *(int*)(fix+1)=(int)(t-(fix+5)); t[0]=0x48;t[1]=0xff;t[2]=0xcb;t[3]=0x0f;t[4]=0x85;*(int*)(t+5)=(int)(first-(t+9));t[9]=0xc3;
   long rounds=60000000/ins; double best=1e99; for(int q=0;q<5;q++){ double a=now(); long n=rounds; __asm__ volatile("mov %0,%%rbx; call *%1"::"r"(n),"r"(first):"rax","rbx","rcx","rdx","rsi","rdi","r8","r9","r10","r11","memory","cc"); a=now()-a; if(a<best)best=a; }
   printf(" %dK %.0f",kb[z],best/rounds/ins*1000); }
  puts(""); }
 // the clock: a chain of additions, one each cycle
 double a=now(); long n=400000000; __asm__ volatile("1: dec %0; jnz 1b":"+r"(n)); printf("M ghz %.2f\n",4e8/(now()-a)); }
