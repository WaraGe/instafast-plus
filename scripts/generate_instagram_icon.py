"""Generate an Instagram-style app icon for the Windows executable."""
from pathlib import Path
from PIL import Image, ImageDraw
import math

N = 512
img = Image.new("RGBA", (N, N))
px = img.load()
stops = [(0.0,(81,91,212)),(0.30,(129,52,175)),(0.55,(221,42,123)),(0.78,(253,89,73)),(1.0,(252,175,69))]
for y in range(N):
    for x in range(N):
        t = max(0,min(1,0.58*(x/N)+0.42*(1-y/N)))
        for (a,ca),(b,cb) in zip(stops,stops[1:]):
            if a<=t<=b:
                k=(t-a)/(b-a)
                px[x,y]=tuple(round(ca[i]*(1-k)+cb[i]*k) for i in range(3))+(255,)
                break
d = ImageDraw.Draw(img)
# White camera glyph with rounded rectangular frame, lens, and flash.
d.rounded_rectangle((106,106,406,406),radius=88,outline="white",width=32)
d.ellipse((196,196,316,316),outline="white",width=30)
d.ellipse((340,153,371,184),fill="white")
Path("assets").mkdir(exist_ok=True)
img.save("assets/instagram.ico",format="ICO",sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
