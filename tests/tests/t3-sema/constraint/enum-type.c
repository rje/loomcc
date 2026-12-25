// loomcc-do: syntax
enum a : unsigned char { A = 255 };
enum b : unsigned char { B = 256 }; // loomcc-diagnostic
enum c : signed char { C = -128, D };
enum d : float { E }; // loomcc-diagnostic
constexpr int k = 5;
int n;
constexpr int m = n; // loomcc-diagnostic
int list[k];
int f(void) { k = 3; return list[0]; } // loomcc-diagnostic
