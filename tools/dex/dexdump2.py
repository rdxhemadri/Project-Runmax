import struct, sys

def uleb(b, i):
    r = 0; s = 0
    while True:
        x = b[i]; i += 1
        r |= (x & 0x7f) << s
        if not (x & 0x80): return r, i
        s += 7

class Dex:
    def __init__(self, path):
        self.d = open(path, 'rb').read()
        d = self.d
        self.str_size, self.str_off = struct.unpack_from('<II', d, 0x38)
        self.type_size, self.type_off = struct.unpack_from('<II', d, 0x40)
        self.proto_size, self.proto_off = struct.unpack_from('<II', d, 0x48)
        self.field_size, self.field_off = struct.unpack_from('<II', d, 0x50)
        self.method_size, self.method_off = struct.unpack_from('<II', d, 0x58)
        self.class_size, self.class_off = struct.unpack_from('<II', d, 0x60)

    def string(self, i):
        off = struct.unpack_from('<I', self.d, self.str_off + 4*i)[0]
        ln, j = uleb(self.d, off)
        end = self.d.index(b'\x00', j)
        return self.d[j:end].decode('utf-8', 'replace')

    def type(self, i):
        idx = struct.unpack_from('<I', self.d, self.type_off + 4*i)[0]
        return self.string(idx)

    def proto(self, i):
        off = self.proto_off + 12*i
        shorty, ret, params_off = struct.unpack_from('<III', self.d, off)
        return self.type(ret)

    def field(self, i):
        off = self.field_off + 8*i
        cls, typ, name = struct.unpack_from('<HHI', self.d, off)
        return self.type(cls), self.string(name)

    def method(self, i):
        off = self.method_off + 8*i
        cls, proto, name = struct.unpack_from('<HHI', self.d, off)
        return self.type(cls), self.string(name), self.proto(proto)

    def classes(self):
        out = []
        for n in range(self.class_size):
            off = self.class_off + 32*n
            cls_idx = struct.unpack_from('<I', self.d, off)[0]
            data_off = struct.unpack_from('<I', self.d, off + 24)[0]
            out.append((self.type(cls_idx), data_off))
        return out

    def class_methods(self, data_off):
        """yield (method_idx, code_off, name)"""
        d = self.d
        if not data_off: return
        i = data_off
        sf, i = uleb(d, i); inf, i = uleb(d, i)
        dm, i = uleb(d, i); vm, i = uleb(d, i)
        for _ in range(sf): _, i = uleb(d, i); _, i = uleb(d, i)
        for _ in range(inf): _, i = uleb(d, i); _, i = uleb(d, i)
        idx = 0
        for n in range(dm + vm):
            diff, i = uleb(d, i); acc, i = uleb(d, i); code, i = uleb(d, i)
            idx += diff
            yield idx, code

    def strings_in_code(self, code_off):
        """decode enough of the instruction stream to find const-string and method refs"""
        d = self.d
        if not code_off: return [], []
        insns_size = struct.unpack_from('<I', d, code_off + 12)[0]
        base = code_off + 16
        strs, meths = [], []
        i = 0
        while i < insns_size:
            w = struct.unpack_from('<H', d, base + 2*i)[0]
            op = w & 0xff
            ln = 1
            try:
                if op == 0x1a:   # const-string
                    idx = struct.unpack_from('<H', d, base + 2*i + 2)[0]
                    strs.append(self.string(idx))
                elif op == 0x1b: # const-string/jumbo
                    idx = struct.unpack_from('<I', d, base + 2*i + 2)[0]
                    strs.append(self.string(idx))
                elif op in (0x6e, 0x6f, 0x70, 0x71, 0x72):  # invoke-*
                    idx = struct.unpack_from('<H', d, base + 2*i + 2)[0]
                    c, nm, pr = self.method(idx)
                    meths.append(c + '.' + nm + pr)
            except Exception:
                pass
            # instruction length table (partial, common cases)
            if op == 0x03 or op in (0x01, 0x02, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09):
                ln = 1
            elif op in (0x13, 0x15, 0x16, 0x19, 0x1a, 0x1c, 0x1f, 0x20, 0x22,
                        0x23, 0x29, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x32, 0x33, 0x34,
                        0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x3b, 0x3c, 0x3d, 0x3e,
                        0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
                        0x49, 0x4a, 0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50, 0x51, 0x52,
                        0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x5b, 0x5c,
                        0x5d, 0x5e, 0x5f, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66,
                        0x67, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d, 0x6e, 0x6f, 0x70,
                        0x71, 0x72):
                ln = 2
            elif op == 0x14 or op == 0x17:
                ln = 3
            elif op == 0x18 or op == 0x1b:
                ln = 3
            elif op in (0x24, 0x25, 0x26, 0x2a, 0x2b, 0x2c, 0x74, 0x75, 0x76, 0x77,
                        0x78, 0x79, 0x7a, 0x7b):
                ln = 3
            elif op in (0x1d, 0x1e, 0x21, 0x27, 0x28):
                ln = 2
            elif op in (0x1f, 0x20, 0x22, 0x23):
                ln = 2
            elif op in (0x2d, 0x2e, 0x2f, 0x30, 0x31):
                ln = 2
            elif op in (0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38):
                ln = 2
            elif op in (0x39, 0x3a, 0x3b, 0x3c, 0x3d):
                ln = 2
            elif op in (0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a):
                ln = 2
            elif op in (0x4b, 0x4c, 0x4d, 0x4e, 0x4f, 0x50, 0x51):
                ln = 2
            elif op in (0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x5b,
                        0x5c, 0x5d, 0x5e, 0x5f, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65,
                        0x66, 0x67, 0x68, 0x69, 0x6a, 0x6b, 0x6c, 0x6d):
                ln = 2
            elif op == 0x73:
                ln = 1
            elif op == 0x90 or op == 0x91:
                ln = 2
            i += ln
        return strs, meths

if __name__ == '__main__':
    path, pat = sys.argv[1], sys.argv[2].lower()
    dx = Dex(path)
    seen = set()
    for cname, doff in dx.classes():
        if pat not in cname.lower(): continue
        print('\n### ' + cname)
        for midx, code in dx.class_methods(doff):
            c, nm, pr = dx.method(midx)
            key = (c, nm, pr)
            if key in seen: continue
            seen.add(key)
            if code:
                ss, mm = dx.strings_in_code(code)
                print(f'  {nm}{pr}')
                for s in dict.fromkeys(ss):
                    print(f'     S: {s}')
                for m in list(dict.fromkeys(mm))[:25]:
                    print(f'     M: {m}')
