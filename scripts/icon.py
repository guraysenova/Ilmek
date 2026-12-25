"""Render Ilmek's loop and commit nodes into native icon resources."""
from pathlib import Path
import sys
from struct import pack
from zlib import compress,crc32
def chunk(tag,data):
 return pack('>I',len(data))+tag+data+pack('>I',crc32(tag+data))
from math import hypot, sqrt

# Match the SVG's large counterclockwise arc and round-ended line segments.
def distance(x, y):
    h = sqrt(69)
    dy = y - (23 - h)
    arc = abs(hypot(x, dy) - 13) if 10 * dy <= abs(x) * h else hypot(abs(x) - 10, y - 23)
    def segment(start, end, length):
        t = max(0, min(length, (start + end) / 2))
        return hypot(start - t, end - t)
    over = segment(x + 10, y - 23, 28)
    under = segment(x + 18, 51 - y, 10)
    return min(min(arc, over, under) - 4, hypot(abs(x) - 18, y - 51) - 7)


def coverage(distance, scale):
    return max(0, min(1, 0.5 - distance / scale))


def masks():
    # The original, narrower menu-bar loop has its own transparent mask.
    loop, tray = bytearray(), bytearray()
    for j in range(128):
        for i in range(128):
            x, y = (i - 63.5) / 2, (j + .5) / 2
            arc = (abs(hypot(x, y - 21) - 15 / sqrt(2)) if y - 21 <= abs(x)
                   else hypot(abs(x) - 7.5, y - 28.5))
            a, b = (y - 36 + x) / sqrt(2), (y - 36 - x) / sqrt(2)
            def tail(u, v):
                return hypot(v, max(0, -15 / sqrt(2) - u, u - 14 * sqrt(2)))
            over = tail(a, b)
            d = min(arc - 3.1, over - 3.1, max(tail(b, a) - 3.1, 5.8 - over),
                    hypot(abs(x) - 14, y - 50) - 5)
            tray.append(round(255 * coverage(d, .5)))
            scale = 68 / 128
            ink = distance((i - 63.5) * scale, (j - 63.5) * scale + 28)
            loop.extend((255, 255, 255, round(255 * coverage(ink, scale))))
    Path('assets/tray.alpha').write_bytes(tray)
    Path('assets/loop.rgba').write_bytes(loop)


def draw(n, mac=False):
    scale = 88 / (n * (0.8 if mac else 1))
    buf = bytearray()
    for j in range(n):
        y = (j + .5 - n / 2) * scale
        for i in range(n):
            x = (i + .5 - n / 2) * scale
            tile = hypot(max(0, abs(x) - 23), max(0, abs(y) - 23)) - 21
            ink = coverage(distance(x, y + 28), scale)
            # Project onto the two gradient axes in ilmek.svg.
            t = min(1, max(0, ((x + 22) * .45 + y + 44) / (88 * (1 + .45**2))))
            f = min(1, max(0, ((x + 14) * 22 + (y + 28) * 57) / (22**2 + 57**2)))
            graphite = (53 - 37*t, 48 - 34*t, 54 - 35*t)
            flare = (255 - 10*f, 147 - 118*f, 65 + 17*f)
            buf.extend(round(a + (b - a)*ink) for a, b in zip(graphite, flare))
            buf.append(round(255 * coverage(tile, scale)))
    if n == 128:
        Path('assets/ilmek-mac.rgba' if mac else 'assets/ilmek.rgba').write_bytes(buf)
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',pack('>IIBBBBB',n,n,8,6,0,0,0))+chunk(b'IDAT',compress(b''.join(b'\0'+buf[i:i+n*4] for i in range(0,len(buf),n*4))))+chunk(b'IEND',b'')
if len(sys.argv) == 3 and sys.argv[1] == '--linux':
    for n in (16, 24, 32, 48, 64, 128, 256, 512):
        folder = Path(sys.argv[2]) / f'{n}x{n}' / 'apps'
        folder.mkdir(parents=True, exist_ok=True)
        # Reuse the exact window and AppImage PNGs without rewriting assets.
        source = {128: 'assets/ilmek.png', 512: 'assets/ilmek-512.png'}.get(n)
        (folder / 'ilmek.png').write_bytes(Path(source).read_bytes() if source else draw(n))
    sys.exit(0)

masks()
png={n:draw(n) for n in [16,32,48,64,128,256,512,1024]}
Path('assets/ilmek.png').write_bytes(png[128])
icons=[16,32,48,64,128,256]
idx=pack('<HHH',0,1,len(icons));data=b''
for n in icons:
 idx+=pack('<BBBBHHII',n%256,n%256,0,0,1,32,len(png[n]),6+16*len(icons)+len(data));data+=png[n]
Path('assets/ilmek.ico').write_bytes(idx+data)
Path('assets/ilmek-512.png').write_bytes(png[512])
mac={n:draw(n,True) for n in png}
data=b''.join(t+pack('>I',8+len(mac[n]))+mac[n] for t,n in [(b'icp4',16),(b'icp5',32),(b'icp6',64),(b'ic07',128),(b'ic08',256),(b'ic09',512),(b'ic10',1024)])
Path('assets/ilmek.icns').write_bytes(b'icns'+pack('>I',8+len(data))+data)
def resource(kind,num,blob):
 return pack('<IIHHHHIHHII',len(blob),32,65535,kind,65535,num,0,0x30 if kind else 0,0,0,0)+blob+b'\0'*(-len(blob)%4)
group=idx[:6]+b''.join(idx[6+i*16:18+i*16]+pack('<H',i+1) for i in range(len(icons)))
Path('assets/ilmek.res').write_bytes(resource(0,0,b'')+b''.join(resource(3,i+1,png[n]) for i,n in enumerate(icons))+resource(14,1,group))
