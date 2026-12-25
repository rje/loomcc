/* What printf and its family have in common: text made from a format, into a
 * string or, piece by piece, to PUT_TEXT(from, length) if that is defined and
 * the string is 0. No floating point. */
#include <stdarg.h>

typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned long u32;

enum { LEFT = 1, ZEROS = 2, PLUS = 4, SPACE = 8, OTHER = 16 };
enum { INT, SHORT, CHAR, LONG };

/* Writes the digits of n before `end`; returns where they start. */
static char *digits_of(char *end, u32 n, u8 base, char letters)
{
    char *p = end;
    u16 k = (u16)n;

    if (base == 10) {
        /* (Four digits at a time, so that most is done with 16 bits.) */
        while (n >> 16) {
            u32 rest = n / 10000;
            u8 i;

            k = (u16)n - (u16)rest * 10000;
            for (i = 0; i < 4; ++i) {
                *--p = '0' + k % 10;
                k /= 10;
            }
            n = rest;
            k = (u16)n;
        }
        while (k) {
            *--p = '0' + k % 10;
            k /= 10;
        }
        return p;
    }
    while (n) {
        u8 d = (u8)n & (base - 1);

        *--p = d < 10 ? '0' + d : letters + d;
        n = base == 16 ? n >> 4 : n >> 3;
    }
    return p;
}

/* `room`: how many characters fit, without the 0 at the end. Returns how many
 * there would be. */
static u16 format(char *to, u16 room, const char *f, va_list args)
{
    /* What does not fit goes here, and is written or forgotten. */
    char held[16];
    char *const start = to;
    char *at = to;
    const u16 fits = room;
    u16 size = room, count = 0;
    u8 c;

#ifdef PUT_TEXT
#define SPILL if (!start) PUT_TEXT(held, sizeof held - room)
    if (!start)
        at = held, room = size = sizeof held;
#else
#define SPILL
#endif
#define PUT(x)                                    \
    do {                                          \
        if (!room) {                              \
            SPILL;                                \
            count += size;                        \
            at = held, room = size = sizeof held; \
        }                                         \
        *at++ = (x);                              \
        --room;                                   \
    } while (0)

    while ((c = *f++) != 0) {
        /* Of `lead`, a sign or 0x, `leads` characters. */
        char digits[12], lead[3], letters = 'a' - 10;
        const char *text = 0;
        char *made = digits;
        u8 flags = 0, base = 10, kind = INT, leads = 0;
        int width = 0, precision = -1, length = 1, zeros = 0;
        u32 n;

        if (c != '%') {
            PUT(c);
            continue;
        }
        for (;; ++f) {
            c = *f;
            if (c == '0') flags |= ZEROS;
            else if (c == '-') flags |= LEFT;
            else if (c == '+') flags |= PLUS;
            else if (c == ' ') flags |= SPACE;
            else if (c == '#') flags |= OTHER;
            else break;
        }
        if (c == '*') {
            c = *++f;
            width = va_arg(args, int);
            if (width < 0)
                flags |= LEFT, width = -width;
        } else {
            for (; c >= '0' && c <= '9'; c = *++f)
                width = width * 10 + (c - '0');
        }
        if (c == '.') {
            precision = 0;
            c = *++f;
            if (c == '*') {
                c = *++f;
                precision = va_arg(args, int);
            } else {
                for (; c >= '0' && c <= '9'; c = *++f)
                    precision = precision * 10 + (c - '0');
            }
        }
        /* (int is 16 bits, long and long long are 32.) */
        for (;; c = *++f) {
            if (c == 'l' || c == 'j') kind = LONG;
            else if (c == 'h') kind = kind == SHORT ? CHAR : SHORT;
            else if (c != 'z' && c != 't') break;
        }
        if (!c)
            break;
        ++f;
        switch (c) {
        case 'c':
            digits[0] = (char)va_arg(args, int);
            break;
        case 's':
            text = va_arg(args, const char *);
            if (!text)
                text = "(null)";
            if (!width && precision < 0) {
                while ((c = *text++) != 0)
                    PUT(c);
                continue;
            }
            for (length = 0; length != precision && text[length]; ++length) {}
            break;
        case 'd':
        case 'i':
            n = kind == LONG ? va_arg(args, u32) : (u32)(long)va_arg(args, int);
            if (kind == CHAR)
                n = (u32)(long)(signed char)n;
            leads = 1;
            if ((long)n < 0)
                lead[0] = '-', n = -n;
            else if (flags & PLUS)
                lead[0] = '+';
            else if (flags & SPACE)
                lead[0] = ' ';
            else
                leads = 0;
            goto number;
        case 'p':
            precision = 6, kind = LONG;
            goto hex;
        case 'X':
            letters = 'A' - 10;
            goto hex;
        case 'x':
        hex:
            base = 16;
            goto plain;
        case 'o':
            base = 8;
            goto plain;
        case 'u':
        plain:
            n = kind == LONG ? va_arg(args, u32) : va_arg(args, u16);
            if (kind == CHAR)
                n = (u8)n;
        number: {
            char *end = digits + sizeof digits;

            if (flags & OTHER && n && base == 16) {
                lead[0] = '0';
                lead[1] = letters + ('x' - 'a' + 10);
                leads = 2;
            }
            made = digits_of(end, n, base, letters);
            if (precision < 0) {
                if (made == end)
                    *--made = '0';
                if ((flags & (ZEROS | LEFT)) == ZEROS)
                    precision = width - leads;
            }
            if (flags & OTHER && base == 8 && (made == end || *made != '0'))
                *--made = '0';
            length = (u16)end - (u16)made;
            zeros = precision - length;
            if (zeros < 0)
                zeros = 0;
            break;
        }
        default: /* %% too */
            digits[0] = c;
        }
        width -= length + zeros + leads;
        if (!(flags & LEFT))
            for (; width > 0; --width)
                PUT(' ');
        if (leads) {
            PUT(lead[0]);
            if (leads > 1)
                PUT(lead[1]);
        }
        for (; zeros > 0; --zeros)
            PUT('0');
        /* (Two loops: a pointer into `digits` has 16 bits.) */
        if (text) {
            for (; length; --length) {
                PUT(*text);
                ++text;
            }
        } else {
            for (; length; --length) {
                PUT(*made);
                ++made;
            }
        }
        for (; width > 0; --width)
            PUT(' ');
    }
    SPILL;
    count += size - room;
    if (start)
        start[count < fits ? count : fits] = 0;
    return count;
}
