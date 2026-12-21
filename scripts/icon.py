"""Render Ilmek's loop and commit nodes into native icon resources."""
from pathlib import Path
from struct import pack
from zlib import compress,crc32
def chunk(tag,data):
 return pack('>I',len(data))+tag+data+pack('>I',crc32(tag+data))
from math import hypot, sqrt

# A continuous loop over two commit nodes. The underpass breaks at the crossover.
def draw(n,mac=False):
 scale=64/(n*(0.8 if mac else 1))
 buf=bytearray()
 def coverage(distance):
  return max(0,min(1,0.5-distance/scale))
 for j in range(n):
  y=(j+.5-n/2)*scale+32
  for i in range(n):
   x=(i+.5-n/2)*scale
   tile=hypot(max(0,abs(x)-17),max(0,abs(y-32)-17))-15
   # Signed distance to a 270 degree arc and its tangent tails.
   arc=abs(hypot(x,y-21)-15/sqrt(2)) if y-21<=abs(x) else hypot(abs(x)-7.5,y-28.5)
   along=(y-36+x)/sqrt(2)
   across=(y-36-x)/sqrt(2)
   over=hypot(across,max(0,-15/sqrt(2)-along,along-14*sqrt(2)))
   under=hypot(along,max(0,-15/sqrt(2)-across,across-14*sqrt(2)))
   thread=min(arc-3.1,over-3.1,max(under-3.1,5.8-over),hypot(abs(x)-14,y-50)-5)
   t=coverage(thread)
   buf.extend((round(19+85*t),round(30+202*t),round(46+139*t),round(255*coverage(tile))))
 if n==128:Path('assets/ilmek-mac.rgba' if mac else 'assets/ilmek.rgba').write_bytes(buf)
 return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',pack('>IIBBBBB',n,n,8,6,0,0,0))+chunk(b'IDAT',compress(b''.join(b'\0'+buf[i:i+n*4] for i in range(0,len(buf),n*4))))+chunk(b'IEND',b'')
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
