#!/usr/bin/env python3
"""Makes inter.bin from Inter Regular and Inter Bold (version 3.19, static fonts). Usage: make.py Regular.ttf Bold.ttf inter.bin

One file has both weights: their outlines have the same points, and Medium and SemiBold lie exactly between them.
All numbers are little endian, in font units (2816 per em).
  u16 glyphs, chars, cases, left classes, right classes, kern values
  chars:   u16 code point each, sorted; then u16 glyph each
  cases:   u16 code point each: characters with another form next to capitals, which is glyph u16 (second array)
  glyphs:  u16 advance (regular), u16 advance (bold), u32 start of the outline, u8 left class, u8 right class
  kerning: a bit for each (left, right) class pair that has a value, a u16 for each left class: values before it, then i16 regular, i16 bold each
  outlines: numbers are zigzag varints. First the number of contours; or 0 and the number of parts, each: glyph, dx, dy, bold dx - dx, bold dy - dy.
            A contour: number of points, then all points: (x step * 2 + on curve), y step, then for all: bold x - x, bold y - y as steps too.
"""
import struct
import sys
from fontTools.ttLib import TTFont

regular, bold = TTFont(sys.argv[1]), TTFont(sys.argv[2])
cmap = regular.getBestCmap()
wanted = [c for c in cmap if 0x20 <= c <= 0x7E or 0xA0 <= c <= 0x17F or c in (0x218, 0x219, 0x21A, 0x21B)
          or 0x386 <= c <= 0x3CE or 0x400 <= c <= 0x45F or c in (0x490, 0x491)
          or 0x2000 <= c <= 0x200A or 0x2010 <= c <= 0x203A or 0x2190 <= c <= 0x23FF or 0x25A0 <= c <= 0x2EFF
          or c in (0x2C6, 0x2DA, 0x2DC, 0x20AC, 0x2116, 0x2122)]
wanted.sort()
case = [(c, cmap[c] + '.case') for c in wanted if cmap[c] + '.case' in regular['glyf'].glyphs]
order, numbers = [], {}


def number(name):
    if name not in numbers:
        numbers[name] = len(order)
        order.append(name)
    return numbers[name]


chars = [(c, number(cmap[c])) for c in wanted]
cases = [(c, number(g)) for c, g in case]
kerned = len(order)  # What follows are only parts of others


def varint(n):
    n = round(n)
    n = n * 2 if n >= 0 else -n * 2 - 1
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128)
        n >>= 7
    out.append(n)
    return bytes(out)


def outline(name):
    r, b = regular['glyf'][name], bold['glyf'][name]
    if r.isComposite():
        parts = list(zip(r.components, b.components))
        assert len(r.components) == len(b.components)
        if all(p.glyphName == q.glyphName and not hasattr(p, 'transform') and not hasattr(q, 'transform') and hasattr(p, 'x') and hasattr(q, 'x') for p, q in parts):
            return varint(0) + varint(len(parts)) + b''.join(varint(number(p.glyphName)) + varint(p.x) + varint(p.y) + varint(q.x - p.x) + varint(q.y - p.y) for p, q in parts)
    (rp, ends, flags), (bp, bends, bflags) = r.getCoordinates(regular['glyf']), b.getCoordinates(bold['glyf'])
    assert list(ends) == list(bends) and [f & 1 for f in flags] == [f & 1 for f in bflags], name
    if not ends:
        return varint(0) + varint(0)
    out, start = varint(len(ends)), 0
    px = py = dx = dy = 0
    for end in ends:
        out += varint(end + 1 - start)
        for i in range(start, end + 1):
            x, y = map(round, rp[i])
            out += varint((x - px) * 2 + (flags[i] & 1)) + varint(y - py)
            px, py = x, y
        for i in range(start, end + 1):
            x, y = (round(bp[i][k]) - round(rp[i][k]) for k in (0, 1))
            out += varint(x - dx) + varint(y - dy)
            dx, dy = x, y
        start = end + 1
    return out


def kerning(font):
    gpos = font['GPOS'].table
    lookups = {i for f in gpos.FeatureList.FeatureRecord if f.FeatureTag == 'kern' for i in f.Feature.LookupListIndex}
    tables = [getattr(s, 'ExtSubTable', s) for i in sorted(lookups) for s in gpos.LookupList.Lookup[i].SubTable]
    rows = []
    for left in order[:kerned]:
        row = []
        found = []
        for t in tables:
            if left not in t.Coverage.glyphs:
                continue
            if t.Format == 1:
                found.append({p.SecondGlyph: p.Value1.XAdvance if p.Value1 else 0 for p in t.PairSet[t.Coverage.glyphs.index(left)].PairValueRecord})
            else:
                found.append((t.Class1Record[t.ClassDef1.classDefs.get(left, 0)].Class2Record, t.ClassDef2.classDefs))
        for right in order[:kerned]:
            value = 0
            for f in found:
                if isinstance(f, dict):
                    if right in f:
                        value = f[right]
                        break
                else:
                    v = f[0][f[1].get(right, 0)].Value1
                    value = getattr(v, 'XAdvance', 0) if v else 0
                    break
            row.append(value)
        rows.append(row)
    return rows


data, starts, i = b'', [], 0
while i < len(order):  # Parts are added on the way
    starts.append(len(data))
    data += outline(order[i])
    i += 1

both = [list(zip(a, b)) for a, b in zip(kerning(regular), kerning(bold))]


def classes(rows):
    known = {}
    return [known.setdefault(tuple(r), len(known)) for r in rows], list(known)


left, unique = classes(both)
right, columns = classes(list(zip(*unique)))
table = list(zip(*columns))
print(len(order), 'glyphs,', len(chars), 'characters, kerning classes', len(table), len(columns))
assert len(table) < 256 and len(columns) < 256
left += [0] * (len(order) - kerned)
right += [0] * (len(order) - kerned)
has, before, values = bytearray((len(table) * len(columns) + 7) // 8), [], []
for l, row in enumerate(table):
    before.append(len(values))
    for r, value in enumerate(row):
        if value != (0, 0):
            has[(l * len(columns) + r) // 8] |= 1 << (l * len(columns) + r) % 8
            values.append(value)

out = struct.pack('<6H', len(order), len(chars), len(cases), len(table), len(columns), len(values))
for pairs in (chars, cases):
    out += b''.join(struct.pack('<H', p[k]) for k in (0, 1) for p in pairs)
for n, name in enumerate(order):
    out += struct.pack('<HHIBB', regular['hmtx'][name][0], bold['hmtx'][name][0], starts[n], left[n], right[n])
out += bytes(has) + b''.join(struct.pack('<H', b) for b in before) + b''.join(struct.pack('<hh', *v) for v in values)
print('outlines', len(data), 'kerning', len(has) + 2 * len(before) + 4 * len(values), 'all', len(out) + len(data))
open(sys.argv[3], 'wb').write(out + data)
