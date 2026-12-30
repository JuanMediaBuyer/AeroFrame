// nc <file> <GiB of memory> <MB/s> <seconds a turn> <turns>: does reading past the file cache spare the memory of a full Mac?
#include <fcntl.h>
#include <mach/mach.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/sysctl.h>
#include <time.h>
#include <unistd.h>
typedef unsigned long long u64; static u64 now(void){return clock_gettime_nsec_np(CLOCK_UPTIME_RAW);}
static u64 rnd(u64*s){*s^=*s<<13;*s^=*s>>7;*s^=*s<<17;return *s;}
static char*mem;static size_t len;static atomic_int stop,nocache;static atomic_ullong touched,slow,slowns,worst,rb,rns,rn,rworst;static const char*path;static double rate;static off_t fsz;static atomic_ullong next;
static void*hot(void*a){u64 s=(u64)a*7919+1;size_t pages=len/16384;while(!stop){for(int i=0;i<64;i++){size_t p=rnd(&s)%pages;if(rnd(&s)%4)p%=pages/2;u64 t=now();mem[p*16384+(s%16384)]++;t=now()-t;touched++;if(t>20000){slow++;slowns+=t;u64 w=worst;while(t>w&&!atomic_compare_exchange_weak(&worst,&w,t));}}usleep(200);}return 0;}
static void*rd(void*a){int f[2];for(int i=0;i<2;i++){f[i]=open(path,O_RDONLY);if(f[i]<0)exit(2);}fcntl(f[1],F_NOCACHE,1);const size_t C=256<<10;char*b;posix_memalign((void**)&b,16384,C);u64 t0=now(),done=0;while(!stop){u64 n=next++;off_t o=(off_t)((n*2654435761ULL)%(u64)(fsz/C-1))*C;u64 t=now();ssize_t r=pread(f[nocache],b,C,o);t=now()-t;if(r>0)rb+=r;rns+=t;rn++;u64 w=rworst;while(t>w&&!atomic_compare_exchange_weak(&rworst,&w,t));done+=C;double due=done/(rate/4)*1e9;u64 e=now()-t0;if(due>e)usleep((due-e)/1000);else if(e>due+5e8){t0=now();done=0;}}return 0;}
static vm_statistics64_data_t vm(void){vm_statistics64_data_t v;mach_msg_type_number_t c=HOST_VM_INFO64_COUNT;host_statistics64(mach_host_self(),HOST_VM_INFO64,(host_info64_t)&v,&c);return v;}
static double swapmb(void){struct xsw_usage x;size_t l=sizeof x;sysctlbyname("vm.swapusage",&x,&l,0,0);return x.xsu_used/1048576.;}
int main(int c,char**v){path=v[1];len=(size_t)(atof(v[2])*1073741824.);rate=atof(v[3])*1e6;int sec=atoi(v[4]),turns=atoi(v[5]);struct stat st;stat(path,&st);fsz=st.st_size;next=now()%1000000;double sw0;
mem=malloc(len);u64 s=99;for(size_t i=0;i<len;i+=8)*(u64*)(mem+i)=(i&32)?rnd(&s):i>>12;printf("filled %.1f GiB, swap %.0f MB\n",len/1073741824.,swapmb());fflush(stdout);
pthread_t h[4],r[4];for(long i=0;i<4;i++){pthread_create(h+i,0,hot,(void*)(i+1));pthread_create(r+i,0,rd,0);}
sleep(4);sw0=swapmb();for(int t=0;t<turns;t++){nocache=(t%4==1||t%4==2);sleep(2);touched=slow=slowns=worst=rb=rns=rn=rworst=0;vm_statistics64_data_t a=vm();sleep(sec);vm_statistics64_data_t b=vm();double k=16384/1048576./sec;
printf("%-8s read %4.0f MB/s, %5.2f ms each, worst %5.1f | decompressed %6.1f compressed %6.1f MB/s, file pages %5.0f MB | touches %6llu, slow %5llu, %6.1f ms/s lost, worst %5.2f ms | swap %.0f\n",nocache?"NOCACHE":"cached",rb/1e6/sec,rns/1e6/(rn?rn:1),rworst/1e6,(b.decompressions-a.decompressions)*k,(b.compressions-a.compressions)*k,b.external_page_count*16384/1048576.,(u64)touched,(u64)slow,slowns/1e6/sec,worst/1e6,swapmb());fflush(stdout);
if(swapmb()-sw0>1500){puts("swap grew too much: stopped");break;}}stop=1;for(int i=0;i<4;i++){pthread_join(h[i],0);pthread_join(r[i],0);}return 0;}
