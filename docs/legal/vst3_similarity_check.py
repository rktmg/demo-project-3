#!/usr/bin/env python3
"""Compare VST3 host source lines (>= 40 chars) with the SDK headers. Usage: vst3_similarity_check.py <sdk_headers_dir> <host_vst3_dir>"""
import re, glob, os, sys
def norm(l): return re.sub(r'\s+', ' ', l.strip().lstrip('/').lstrip('*').strip())
sdk = set()
for f in glob.glob(os.path.join(sys.argv[1], '**/*.h'), recursive=True):
    for l in open(f, errors='ignore'):
        n = norm(l)
        if len(n) >= 40: sdk.add(n)
hits, tot = [], 0
for f in glob.glob(os.path.join(sys.argv[2], '*.rs')):
    for i, l in enumerate(open(f), 1):
        n = norm(l.replace('//!', '').replace('///', '').replace('//', ''))
        if len(n) >= 40:
            tot += 1
            if n in sdk: hits.append((os.path.basename(f), i, n[:100]))
print("lines >= 40 chars checked:", tot, "verbatim in SDK:", len(hits))
for h in hits: print(h)
