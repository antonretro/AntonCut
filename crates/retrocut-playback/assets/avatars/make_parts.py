
"""Author the layered sprite sheet used by the AntonCut character builder."""
from pathlib import Path
from math import cos, sin, tau
from PIL import Image, ImageDraw

SIDE, AA, COLUMNS = 306, 3, 8
layers = []

def part():
    image = Image.new("RGBA", (SIDE * AA, SIDE * AA))
    layers.append(image)
    d = ImageDraw.Draw(image)

    def fit(box):
        return tuple(round(n * AA) for n in box)

    def ellipse(box, v=255, outline=None, width=1):
        d.ellipse(fit(box), fill=f(v), outline=f(outline) if outline is not None else None, width=width * AA)

    def rect(box, radius, v=255, outline=None, width=1):
        d.rounded_rectangle(fit(box), round(radius * AA), fill=f(v),
                            outline=f(outline) if outline is not None else None, width=width * AA)

    def line(points, width, v=255):
        pts = [fit(p) for p in points]
        d.line(pts, fill=f(v), width=width * AA, joint="curve")
        r = width * AA / 2
        for x, y in (pts[0], pts[-1]):
            d.ellipse((x-r,y-r,x+r,y+r),fill=f(v))

    def arc(box, start, end, width, v=255):
        d.arc(fit(box), start, end, fill=f(v), width=width * AA)

    def polygon(points, v=255):
        d.polygon([fit(p) for p in points], fill=f(v))

    def f(v):
        return (v,v,v,255) if isinstance(v,int) else v
    return ellipse, rect, line, arc, polygon

# Back of each hairstyle, behind the face.
for hair in range(8):
    e,r,l,a,p = part()
    if hair == 1:
        for x,y,radius in [(82,106,38),(65,144,29),(73,176,30),(225,105,40),
                           (241,140,31),(232,172,29),(215,197,27),(86,203,26)]:
            e((x-radius,y-radius,x+radius,y+radius), 180)
    if hair == 2:
        r((63,40,244,233),57,182)
    if hair == 3:
        for x in (76,230):
            for index in range(6):
                y=133+16*index
                e((x-13-(index%2)*3,y-14,x+15,y+14), 171+17*(index%2))
            r((x-11,223,x+11,231),4,224)
            e((x-8,231,x+8,247),133)
    if hair == 5:
        e((42,20,264,201),188)

# Body, then face silhouettes. The neck and the collar are separate colors.
e,r,l,a,p=part()
r((45,252,261,324),39,255)
r((57,248,249,322),42,255)
e((120,237,186,279),197)
e,r,l,a,p=part()
r((132,212,174,271),16,236)
for face in range(3):
    e,r,l,a,p=part()
    e((62,139,98,175),241)
    e((209,139,245,175),241)
    if face==0:
        r((78,57,229,246),73)
    elif face==1:
        e((73,65,234,245))
    else:
        r((77,59,230,243),54)

# Front of the hair. Grayscale values multiply the chosen hair color.
for hair in range(8):
    e,r,l,a,p=part()
    if hair==0:
        r((73,38,230,111),33,198)
        r((69,29,223,101),32)
        r((142,68,246,109),20,219)
        e((72,69,124,127))
    elif hair==1:
        e((65,39,242,122),185)
        for x,y,rad in [(79,78,28),(105,51,32),(142,44,34),(178,45,33),
                        (211,57,31),(232,82,28),(76,110,23),(222,113,22)]:
            e((x-rad,y-rad,x+rad,y+rad),194)
            e((x-rad+2,y-rad-2,x+rad-2,y+rad-5),255)
            a((x-13,y-17,x+11,y+12),205,302,3,223)
    elif hair==2:
        r((62,43,245,121),41)
        r((64,84,91,203),12,217)
        r((217,85,243,205),12,203)
        e((128,55,232,116),227)
        r((77,35,177,103),31,255)
    elif hair==3:
        r((73,33,233,120),42,225)
        for x in (91,110,129,148,167,186,205,224):
            a((x-21,49,x+8,133),180,282,4,157)
        r((68,85,88,136),10,200)
        r((218,85,238,136),10,200)
    elif hair==4:
        e((75,57,232,163))
        r((76,99,231,123),7,226)
        # Clip the hair at the hairline.
        layers[-1].paste((0,0,0,0),(91*AA,115*AA,216*AA,190*AA))
        layers[-1].paste((0,0,0,0),(0,129*AA,SIDE*AA,190*AA))
    elif hair==5:
        e((52,24,254,141))
        for i in range(12):
            x=153 + 89*cos(tau*i/12)
            y=80 + 47*sin(tau*i/12)
            if y < 111:
                e((x-19,y-19,x+19,y+19),241 if i%2 else 255)
        r((78,91,230,119),12,222)
    elif hair==6:
        r((70,38,239,117),36)
        r((70,74,97,153),13,211)
        r((209,68,237,143),13,220)
        a((92,49,216,109),199,321,3,228)

# Nose (skin tint) and brows (hair tint).
for nose in range(4):
    e,r,l,a,p=part()
    if nose==0:
        l([(153,149),(153,165),(157,168),(164,168)],3,205)
    elif nose==1:
        e((146,160,164,170),220)
        a((145,155,166,170),14,163,2,196)
    elif nose==2:
        l([(151,141),(150,167),(156,172),(167,172)],3,194)
for brow in range(4):
    e,r,l,a,p=part()
    for x in (119,184):
        if brow==0:
            a((x-17,115,x+17,129),190,350,3,216)
        elif brow==1:
            l([(x-14,121),(x+14,120)],3,222)
        elif brow==2:
            a((x-18,113,x+18,128),185,358,5,210)

# Eye base (fixed), then iris mask, for three styles and a blink.
for style in range(4):
    e,r,l,a,p=part()
    for x in (119,184):
        if style==3:
            a((x-14,128,x+14,145),19,161,3,(77,48,42,255))
        elif style==2:
            e((x-17,121,x+17,155),(38,24,21,255))
            e((x-7,131,x+7,145),(255,251,247,255))
        else:
            h=13 if style==0 else 10
            e((x-18,138-h,x+18,138+h),(78,46,45,255))
            e((x-16,139-h,x+16,137+h),(255,250,240,255))
for style in range(2):
    e,r,l,a,p=part()
    for x in (121,186):
        rad=8 if style==0 else 6
        e((x-rad,138-rad,x+rad,138+rad),255)
        e((x-4,134,x+4,142),86)
        e((x-5,132,x-1,136),(255,255,255,236))
# Mouth silhouettes in the same pose order as the Illustrator art.
for shape in range(3):
    for pose in range(6):
        e,r,l,a,p=part()
        w=[47,27,24,40,22,42][pose] + [0,-6,8][shape]
        h=[22,0,13,23,24,12][pose]
        if pose==1:
            a((153-w/2,187,153+w/2,201),20,160,2,255)
        else:
            e((153-w/2,198-h/2,153+w/2,198+h/2))
# Teeth and tongue details, on top of the colored mouth.
for shape in range(3):
    for pose in range(6):
        e,r,l,a,p=part()
        w=[47,27,24,40,22,42][pose] + [0,-6,8][shape]
        if pose in (0,5):
            r((153-w*.38,191 if pose==0 else 195,153+w*.38,197 if pose==0 else 198),2,(255,249,241,255))
        elif pose==3:
            e((153-w*.24,201,153+w*.24,206),(205,112,110,255))
# Accessories (transparent where the eyes and artwork show through).
for accessory in range(6):
    e,r,l,a,p=part()
    if accessory in (1,2):
        for x in (119,184):
            if accessory==1:
                r((x-25,121,x+25,155),8,None,255,4)
            else:
                e((x-23,117,x+23,160),None,255,4)
        l([(143,135),(151,132),(160,135)],3)
    elif accessory==3:
        for x,y in [(100,166),(109,162),(118,164),(128,162),(177,163),(187,164),(195,161),(204,165)]:
            e((x-1.4,y-1.4,x+1.4,y+1.4),194)
    elif accessory==4:
        for x in (73,233):
            e((x-7,162,x+7,183),None,255,3)
    elif accessory==5:
        for x in (119,184):
            points=[]
            for index in range(10):
                angle=-tau/4+index*tau/10
                radius=24 if index%2==0 else 12
                points.append((x+radius*cos(angle),137+radius*sin(angle)))
            l(points+[points[0]],4)
        l([(140,139),(152,136),(164,139)],3)

sheet=Image.new("RGBA",(COLUMNS*SIDE,((len(layers)+COLUMNS-1)//COLUMNS)*SIDE))
for index,layer in enumerate(layers):
    sheet.paste(layer.resize((SIDE,SIDE),Image.Resampling.LANCZOS),((index%COLUMNS)*SIDE,(index//COLUMNS)*SIDE))
sheet.save(Path(__file__).with_name("parts.png"),optimize=True)

