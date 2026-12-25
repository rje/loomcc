#ifndef __LOOMCC_STDIO_H
#define __LOOMCC_STDIO_H
#include <stddef.h>
typedef struct __loomcc_file FILE;
extern FILE *stdout;
extern FILE *stderr;
int printf(const char *fmt, ...);
int fprintf(FILE *f, const char *fmt, ...);
int sprintf(char *s, const char *fmt, ...);
int putchar(int c);
int puts(const char *s);
#ifdef __LOOMCC_STANDALONE__ /* (PVSnesLib does not have these.) */
#include <stdarg.h>
int snprintf(char *s, size_t n, const char *fmt, ...);
int vsnprintf(char *s, size_t n, const char *fmt, va_list args);
int vsprintf(char *s, const char *fmt, va_list args);
int vprintf(const char *fmt, va_list args);
#endif
#define EOF (-1)
#endif
