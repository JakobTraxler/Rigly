"""Neutralisiert falsche 32-Bit-Adresskorrekturen in einer 64-Bit-EXE.

Der ld aus binutils/mingw trägt für TLS-Zugriffe (SECREL32) fälschlich HIGHLOW-Korrekturen ein. Windows verschiebt
die EXE im Speicher und zerstört damit die Zugriffe: Absturz noch vor main(). In 64-Bit-EXEs gibt es diesen Typ sonst nicht.
"""
import struct
import sys

p = sys.argv[1]
b = bytearray(open(p, "rb").read())
pe = struct.unpack_from("<I", b, 0x3C)[0]
assert b[pe:pe + 4] == b"PE\0\0" and struct.unpack_from("<H", b, pe + 24)[0] == 0x20B, "keine 64-Bit-EXE"
rva, groesse = struct.unpack_from("<II", b, pe + 24 + 112 + 5 * 8)
n, opt = struct.unpack_from("<H", b, pe + 6)[0], struct.unpack_from("<H", b, pe + 20)[0]
for i in range(n):
    vs, va, rs, ro = struct.unpack_from("<IIII", b, pe + 24 + opt + i * 40 + 8)
    if va <= rva < va + max(vs, rs):
        o = ro + rva - va
ende, weg = o + groesse, 0
while o < ende:
    _, l = struct.unpack_from("<II", b, o)
    if l < 8:
        break
    for x in range(o + 8, o + l, 2):
        w = struct.unpack_from("<H", b, x)[0]
        if w >> 12 == 3:
            struct.pack_into("<H", b, x, w & 0xFFF)
            weg += 1
    o += l
open(p, "wb").write(b)
print(f"{weg} falsche Adresskorrekturen entfernt")
