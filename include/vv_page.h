/* SPDX-License-Identifier: GPL-2.0-only OR Apache-2.0 */
/* Copyright 2026 Cristian Cezar Moisés */
#ifndef VV_PAGE_H
#define VV_PAGE_H

#define VV_PAGE_LIMIT 65536u

/*
 * Reserve disjoint ranges for independent pages in a 16-bit position map.
 * The final possible insertion starts four bytes before the end. Zero is
 * never a stored position. A base of one tells the caller to clear the map
 * before the first lookup. A zero result permits no lookups or insertions.
 */
/*@
  requires \valid(next) && \initialized(next);
  assigns *next;
  ensures length < 4 || length > 65536 ==> \result == 0 && *next == \old(*next);
  ensures 4 <= length <= 65536 ==>
      1 <= \result && \result + length - 4 <= 65535 &&
      *next == \result + length - 3 &&
      (\result == 1 || \result == \old(*next));
  ensures 4 <= length <= 65536 && 1 <= \old(*next) <= 65539 - length ==>
      \result == \old(*next);
*/
static inline unsigned int vv_page_begin(unsigned int *next, unsigned int length)
{
	unsigned int base, positions;

	if (length < 4 || length > VV_PAGE_LIMIT)
		return 0;
	positions = length - 3;
	base = *next;
	if (!base || base > VV_PAGE_LIMIT - positions)
		base = 1;
	*next = base + positions;
	return base;
}

#endif
