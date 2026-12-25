#ifndef __LOOMCC_STDLIB_H
#define __LOOMCC_STDLIB_H
#include <stddef.h>
void exit(int status);
void abort(void);
int abs(int x);
void *malloc(size_t n);
void free(void *p);
void *calloc(size_t n, size_t m);
int atoi(const char *s);
#ifdef __LOOMCC_STANDALONE__ /* (PVSnesLib does not have these, or in other forms.) */
long atol(const char *s);
long strtol(const char *s, char **end, int base);
long labs(long x);
void *realloc(void *p, size_t n);
void qsort(void *list, size_t count, size_t size, int (*compare)(const void *, const void *));
#define RAND_MAX 32767
int rand(void);
void srand(unsigned seed);
#endif
#define EXIT_SUCCESS 0
#define EXIT_FAILURE 1
#endif
