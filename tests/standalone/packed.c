/* `packed` has an effect without PVSnesLib. */
struct __attribute__((packed)) a { char a; int b; };
struct b { char a; long b; } __attribute__((packed));
_Static_assert(sizeof(struct a) == 3 && sizeof(struct b) == 5, "");
int main(void) { return 0; }
