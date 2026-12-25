#ifndef __LOOMCC_STDDEF_H
#define __LOOMCC_STDDEF_H
typedef unsigned int size_t;
typedef int ptrdiff_t;
typedef unsigned short wchar_t;
typedef void *nullptr_t;
#ifndef NULL
#define NULL ((void *)0)
#endif
#ifndef unreachable
#define unreachable() __builtin_unreachable()
#endif
#define offsetof(t, m) __builtin_offsetof(t, m)
#endif
