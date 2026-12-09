import struct, sys, os

def uleb128(b, i):
    r = 0; s = 0
    while True:
        x = b[i]; i += 1
        r |= (x & 0x7f) << s
        if not (x & 0x80): return r, i
        s += 7

def dex_strings(path):
    d = open(path, 'rb').read()
    if d[:4] != b'dex\n': return []
    string_ids_size, string_ids_off = struct.unpack_from('<II', d, 0x38)
    out = []
    for n in range(string_ids_size):
        off = struct.unpack_from('<I', d, string_ids_off + 4*n)[0]
        ln, i = uleb128(d, off)
        end = d.index(b'\x00', i)
        out.append(d[i:end].decode('utf-8', 'replace'))
    return out

if __name__ == '__main__':
    for p in sys.argv[1:]:
        ss = dex_strings(p)
        name = os.path.basename(p) + '.strings'
        with open('/tmp/dexstr/' + name, 'w') as f:
            f.write('\n'.join(ss))
        print(p, len(ss))
