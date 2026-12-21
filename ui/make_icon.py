"""Original dotStacK logo: three rounded red tiles on transparent background.
Only build tools use Python; no dependency in the executable.
"""
import argparse
import binascii
import ctypes
from pathlib import Path
import struct
import zlib

COLOR = (230, 59, 69)
TILES = ((2, 2, 15, 30), (17, 2, 30, 15), (17, 17, 30, 30))
RADIUS = 1.25
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
ICON_ID = 101

def inside(px, py):
    for x0, y0, x1, y1 in TILES:
        if x0 <= px < x1 and y0 <= py < y1:
            cx = min(max(px, x0 + RADIUS), x1 - RADIUS)
            cy = min(max(py, y0 + RADIUS), y1 - RADIUS)
            if (px - cx)**2 + (py - cy)**2 <= RADIUS**2:
                return True
    return False

def raster(n):
    out = bytearray()
    for y in range(n):
        for x in range(n):
            coverage = sum(inside((x+(sx+.5)/4)*32/n, (y+(sy+.5)/4)*32/n)
                           for sy in range(4) for sx in range(4))
            out.extend((*COLOR, round(255*coverage/16)) if coverage else (0,0,0,0))
    return bytes(out)

def chunk(kind, body):
    return struct.pack(">I",len(body))+kind+body+struct.pack(">I",binascii.crc32(kind+body)&0xffffffff)

def png(n, rgba):
    rows = b"".join(b"\0"+rgba[y*n*4:(y+1)*n*4] for y in range(n))
    return (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",n,n,8,6,0,0,0))
            +chunk(b"IDAT",zlib.compress(rows,9))+chunk(b"IEND",b""))

def dib(n, rgba):
    # Conventional 32-bit BGRA DIB + DWORD-aligned one-bit AND mask.
    rows = bytearray()
    masks = bytearray()
    stride = ((n+31)//32)*4
    for y in reversed(range(n)):
        mask = bytearray(stride)
        for x in range(n):
            r,g,b,a = rgba[(y*n+x)*4:(y*n+x)*4+4]
            rows.extend((b,g,r,a))
            if not a:
                mask[x//8] |= 0x80 >> (x%8)
        masks.extend(mask)
    return struct.pack("<IiiHHIIiiII",40,n,n*2,1,32,0,len(rows),0,0,0,0)+rows+masks

def build(directory):
    directory.mkdir(parents=True,exist_ok=True)
    images = []
    for n in SIZES:
        rgba = raster(n)
        picture = png(n,rgba) if n==256 else dib(n,rgba)
        images.append((n,picture))
        if n==256:
            (directory/"dotstack-logo.png").write_bytes(picture)
    offset = 6 + len(images)*16
    header = bytearray(struct.pack("<HHH",0,1,len(images)))
    for n,picture in images:
        header.extend(struct.pack("<BBBBHHII",n%256,n%256,0,0,1,32,len(picture),offset))
        offset += len(picture)
    (directory/"dotstack.ico").write_bytes(header+b"".join(p for _,p in images))
    (directory/"dotstack.rc").write_text(f'{ICON_ID} ICON "dotstack.ico"\n',encoding="ascii")

def verify_exe(exe, ico):
    """Read actual RT_GROUP_ICON/RT_ICON resources from the linked PE."""
    kernel = ctypes.WinDLL("kernel32",use_last_error=True)
    kernel.LoadLibraryExW.argtypes = [ctypes.c_wchar_p,ctypes.c_void_p,ctypes.c_uint]
    kernel.LoadLibraryExW.restype = ctypes.c_void_p
    kernel.FindResourceW.argtypes = [ctypes.c_void_p,ctypes.c_void_p,ctypes.c_void_p]
    kernel.FindResourceW.restype = ctypes.c_void_p
    kernel.SizeofResource.argtypes = [ctypes.c_void_p,ctypes.c_void_p]
    kernel.SizeofResource.restype = ctypes.c_uint
    kernel.LoadResource.argtypes = [ctypes.c_void_p,ctypes.c_void_p]
    kernel.LoadResource.restype = ctypes.c_void_p
    kernel.LockResource.argtypes = [ctypes.c_void_p]
    kernel.LockResource.restype = ctypes.c_void_p
    kernel.FreeLibrary.argtypes = [ctypes.c_void_p]
    mod = kernel.LoadLibraryExW(str(exe.resolve()),None,2) # LOAD_LIBRARY_AS_DATAFILE
    if not mod:
        raise ctypes.WinError(ctypes.get_last_error())
    def resource(kind, name):
        ref=kernel.FindResourceW(mod,name,kind)
        if not ref:
            raise ctypes.WinError(ctypes.get_last_error())
        size=kernel.SizeofResource(mod,ref)
        ptr=kernel.LockResource(kernel.LoadResource(mod,ref))
        assert ptr and size
        return ctypes.string_at(ptr,size)
    try:
        group=resource(14,ICON_ID)
        assert struct.unpack_from("<HHH",group)==(0,1,len(SIZES))
        data=ico.read_bytes()
        for i,n in enumerate(SIZES):
            w,h,_,_,planes,bpp,length,rid=struct.unpack_from("<BBBBHHIH",group,6+i*14)
            iw,ih,_,_,_,_,size,start=struct.unpack_from("<BBBBHHII",data,6+i*16)
            assert (w,h,planes,bpp,length)==(n%256,n%256,1,32,size)
            assert (w,h)==(iw,ih)
            assert resource(3,rid)==data[start:start+size],f"Icon image {n}px mismatch"
        print(f"PE icon resource {ICON_ID} verified: {SIZES}")
    finally:
        kernel.FreeLibrary(mod)

if __name__ == "__main__":
    ap=argparse.ArgumentParser()
    ap.add_argument("directory",type=Path)
    ap.add_argument("--verify-exe",type=Path)
    args=ap.parse_args()
    if args.verify_exe:
        verify_exe(args.verify_exe,args.directory/"dotstack.ico")
    else:
        build(args.directory)
