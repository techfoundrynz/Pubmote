// a * b + c with one rounding, in integers only, so it does not change a floating point register.
#include <stdint.h>
uint32_t fma_save[9];

static void unpack(uint32_t u, int *exponent, uint64_t *mantissa) {
  int e = u >> 23 & 255;
  *mantissa = (u & 0x7fffff) | (e ? 0x800000 : 0);
  *exponent = (e ? e : 1) - 150;
}
uint32_t fma_soft(uint32_t a, uint32_t b, uint32_t c, uint32_t negate) {
  int ea, eb, ec;
  uint64_t ma, mb, mc;
  a ^= negate << 31;
  uint32_t sp = (a ^ b) & 0x80000000, sc = c & 0x80000000;
  if ((a << 1) > 0xff000000 || (b << 1) > 0xff000000 || (c << 1) > 0xff000000)
    return 0x7fc00000;
  if ((a << 1) == 0xff000000 || (b << 1) == 0xff000000) { // infinity
    if (!(a << 1) || !(b << 1) || ((c << 1) == 0xff000000 && sp != sc))
      return 0x7fc00000;
    return sp | 0x7f800000;
  }
  if ((c << 1) == 0xff000000)
    return c;
  unpack(a, &ea, &ma);
  unpack(b, &eb, &mb);
  unpack(c, &ec, &mc);
  uint64_t p = ma * mb;
  int ep = ea + eb;
  if (!p && !mc)
    return sp == sc ? sp : 0;
  if (!p)
    return c;
  // Both to 62 bits, then the smaller one is shifted right. Bits that fall out leave a sticky bit.
  while (!(p >> 61))
    p <<= 1, ep--;
  if (mc)
    while (!(mc >> 61))
      mc <<= 1, ec--;
  else
    ec = ep;
  int d = ep - ec;
  uint64_t *low = d > 0 ? &mc : &p;
  if (d < 0)
    ep = ec, d = -d;
  if (d > 63)
    *low = *low != 0;
  else if (d)
    *low = *low >> d | ((*low << (64 - d)) != 0);
  uint64_t m;
  uint32_t sign = sp;
  if (sp == sc)
    m = p + mc;
  else if (p >= mc)
    m = p - mc;
  else
    m = mc - p, sign = sc;
  if (!m)
    return 0;
  while (!(m >> 63))
    m <<= 1, ep--;
  int e = ep + 63 + 127; // biased exponent
  int drop = 40;
  if (e < 1) { // subnormal
    drop += 1 - e;
    e = 1;
    if (drop > 63)
      return sign;
  }
  uint64_t rest = m << (64 - drop), keep = m >> drop;
  if (rest > 1ULL << 63 || (rest == 1ULL << 63 && keep & 1))
    keep++;
  uint32_t r = keep + ((uint32_t)(e - 1) << 23); // a carry moves into the exponent
  return r >= 0x7f800000 ? sign | 0x7f800000 : sign | r;
}
