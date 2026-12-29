#!/usr/bin/env python3
"""Counts the instructions past ARMv8.2 in the code of a prepared cache's libraries: what is left traps on older phones (androk/src/isa.rs does some).

newer_isa.py <folder of the cache>
"""
import glob
import os
import struct
import sys

import numpy as np

KINDS = {  # name: [(mask, value)]; done: isa.rs has it
    "LDAPUR/STLUR (done)": [(0x3F200C00, 0x19000000)], "LDAPR (done)": [(0x3FFFFC00, 0x38BFC000)], "FJCVTZS (done)": [(0xFFFFFC00, 0x1E7E0000)],
    "PAC (done)": [(0xFFFFC000, 0xDAC10000), (0xFEDFF800, 0xD61F0800), (0xFFFFFBFF, 0xD65F0BFF)], "SHA3 (done)": [(0xFF808000, 0xCE000000), (0xFFE00000, 0xCE800000), (0xFFE0FC00, 0xCE608C00)],
    "SHA512 (done)": [(0xFFE0F000, 0xCE608000), (0xFFFFFC00, 0xCEC08000)], "FLAGM (done)": [(0xFFFFFFFF, 0xD500401F), (0xFFE07C10, 0xBA000400), (0xFFFFBC1F, 0x3A00080D), (0xFFFFFFDF, 0xD500401F)],
    "FRINTTS (done)": [(0xFFBE7C00, 0x1E284000)], "SB (done)": [(0xFFFFFFFF, 0xD50330FF)], "DIT (done)": [(0xFFFFF0FF, 0xD503405F), (0xFFDFFFE0, 0xD51B42A0)],
    "FCMLA/FCADD": [(0xBF20E400, 0x2E00C400), (0xBF20EC00, 0x2E00E400)], "FHM": [(0xBFE0FC00, 0x0E20EC00), (0xBFE0FC00, 0x2E20CC00), (0xBFE0FC00, 0x0EA0EC00), (0xBFE0FC00, 0x2EA0CC00)],
    "I8MM": [(0xFFE0FC00, 0x4E80A400), (0xFFE0FC00, 0x6E80A400), (0xFFE0FC00, 0x4E80AC00), (0xBFE0FC00, 0x0E809C00)], "BF16": [(0xBFE0FC00, 0x2E40FC00), (0xBFFFFC00, 0x0EA16800), (0xFFE0FC00, 0x6E40EC00)],
    "MOPS": [(0x3F200C00, 0x19000400)], "LRCPC3": [(0xBFE0FC00, 0x99000800), (0xBFE0FC00, 0x99400800), (0x3FFFFC00, 0x19800800)], "RNDR": [(0xFFFFFFC0, 0xD53B2400)], "SME/SVE": [(0xFFFFF0FF, 0xD503417F & 0xFFFFF0FF)],
}
total = dict.fromkeys(KINDS, 0)
where = {name: {} for name in KINDS}
words = 0
folder = sys.argv[1]
name = "dyld_shared_cache_arm64e_x1" if os.path.exists(folder + "/dyld_shared_cache_arm64e_x1") else "dyld_shared_cache_arm64e"
parts = []  # address, size, the file's bytes there
for path in sorted(glob.glob(os.path.join(folder, name + "*"))):
    with open(path, "rb") as f: head = f.read(0x1000)
    if head[:7] != b"dyld_v1": continue
    at, count = struct.unpack_from("<II", head, 0x10)
    for i in range(count):
        addr, size, off, _, prot = struct.unpack_from("<QQQII", head, at + i * 32)
        if prot & 4 and size: parts.append((addr, size, np.memmap(path, "u1", "r", off, size)))


def read(addr, size):
    for a, n, b in parts:
        if a <= addr and addr + size <= a + n: return b[addr - a:addr - a + size].tobytes()


with open(os.path.join(folder, name), "rb") as f:
    f.seek(0x1C0); at, count = struct.unpack("<II", f.read(8))
    f.seek(at); images = f.read(count * 32)
    for i in range(count):
        base, _, _, text, _ = struct.unpack_from("<QQQII", images, i * 32)
        f.seek(text); library = f.read(200).split(b"\0")[0].decode()
        head = read(base, 32)
        if not head: continue
        commands, size = struct.unpack_from("<II", head, 16)
        body, c = read(base + 32, size), 0
        for _ in range(commands):  # the sections of instructions
            cmd, length = struct.unpack_from("<II", body, c)
            if cmd == 0x19:
                for s in range(struct.unpack_from("<I", body, c + 64)[0]):
                    addr, n = struct.unpack_from("<QQ", body, c + 72 + s * 80 + 32)
                    if not struct.unpack_from("<I", body, c + 72 + s * 80 + 64)[0] & 0x80000400: continue
                    code = read(addr + 3 & ~3, max(n - 3, 0) & ~3)
                    if not code: continue
                    w = np.frombuffer(code, "<u4"); words += len(w)
                    for kind, forms in KINDS.items():
                        k = int(sum(np.count_nonzero(w & m == v) for m, v in forms))
                        if k: total[kind] += k; where[kind][library] = where[kind].get(library, 0) + k
            c += length
print(f"{words} words of code in {count} libraries; of these:")
for kind, n in total.items():
    print(f"{n:10} {kind}: " + ", ".join(f"{l.rsplit('/', 1)[-1]} {k}" for l, k in sorted(where[kind].items(), key=lambda x: -x[1])[:12]))
