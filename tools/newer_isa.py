#!/usr/bin/env python3
"""Counts the instructions past ARMv8.2 in a prepared cache's code: what is left traps on older phones (androk/src/isa.rs does some).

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
words = 0
for path in sorted(glob.glob(os.path.join(sys.argv[1], "dyld_shared_cache_arm64e*"))):
    with open(path, "rb") as f: head = f.read(0x1000)
    if head[:7] != b"dyld_v1": continue
    at, count = struct.unpack_from("<II", head, 0x10)
    for i in range(count):
        _, size, off, _, prot = struct.unpack_from("<QQQII", head, at + i * 32)
        if not prot & 4 or not size: continue
        w = np.fromfile(path, "<u4", size // 4, offset=off)
        words += len(w)
        for name, forms in KINDS.items(): total[name] += int(sum(np.count_nonzero(w & m == v) for m, v in forms))
print(f"{words} words; of these, constants among them:")
for name, n in total.items(): print(f"{n:10} {name}")
