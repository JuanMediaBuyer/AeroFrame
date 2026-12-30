// Whether a thread's caught faults in Wine's Unix code let signals in on other threads (wine-signal-mask.sh).
// Four threads read a page that is not there, which Wine catches; four ask the server without a pause; the main thread
// suspends those four in turn, which is a signal to each. Where the faults open the other threads' masks, an answer goes
// to the wrong reader and a thread waits for ever. The watching thread asks the server nothing, so it always gets to say.
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>

enum { READERS = 4, ASKERS = 4, ALL = READERS + ASKERS };
static volatile LONG turns[ALL], suspended;
static LARGE_INTEGER rate;

static double seconds(void) {
  LARGE_INTEGER t;
  QueryPerformanceCounter(&t);
  return (double)t.QuadPart / rate.QuadPart;
}

static DWORD WINAPI reads(void *turn) {
  char bytes[64];
  SIZE_T got;
  for (;;) {
    ReadProcessMemory(GetCurrentProcess(), (void *)0x10, bytes, sizeof bytes, &got);
    InterlockedIncrement(turn);
  }
}

static DWORD WINAPI asks(void *turn) {
  HANDLE mutex = CreateMutexA(NULL, FALSE, NULL), copy;
  for (;;) {
    if (DuplicateHandle(GetCurrentProcess(), mutex, GetCurrentProcess(), &copy, 0, FALSE, DUPLICATE_SAME_ACCESS)) CloseHandle(copy);
    InterlockedIncrement(turn);
  }
}

static DWORD WINAPI watches(void *length) {
  LONG last[ALL + 1] = {0};
  double start = seconds(), moved[ALL + 1];
  for (int i = 0; i <= ALL; i++) moved[i] = start;
  while (seconds() - start < *(double *)length) {
    for (double t = seconds(); seconds() - t < 0.05;) YieldProcessor();
    for (int i = 0; i <= ALL; i++) {
      LONG now = i < ALL ? turns[i] : suspended;
      if (now != last[i]) last[i] = now, moved[i] = seconds();
      if (seconds() - moved[i] < 3) continue;
      printf("stopped: %s has not moved for 3 s (%.1f s after the start)\n",
             i == ALL ? "the main thread" : i < READERS ? "a reader" : "an asker", seconds() - start);
      fflush(stdout);
      TerminateProcess(GetCurrentProcess(), 1);
    }
  }
  printf("ran on: %ld suspensions\n", suspended);
  fflush(stdout);
  TerminateProcess(GetCurrentProcess(), 0);
  return 0;
}

int main(int count, char **words) {
  static double length;
  HANDLE threads[ALL];
  QueryPerformanceFrequency(&rate);
  length = count > 1 ? atof(words[1]) : 5;
  for (int i = 0; i < ALL; i++) threads[i] = CreateThread(NULL, 0, i < READERS ? reads : asks, (void *)&turns[i], 0, NULL);
  CreateThread(NULL, 0, watches, &length, 0, NULL);
  for (;;)
    for (int i = READERS; i < ALL; i++) {
      CONTEXT context = {.ContextFlags = CONTEXT_CONTROL};
      if (SuspendThread(threads[i]) == (DWORD)-1) continue;
      GetThreadContext(threads[i], &context);
      ResumeThread(threads[i]);
      InterlockedIncrement(&suspended);
    }
}
