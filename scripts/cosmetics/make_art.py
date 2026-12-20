# Draws the Shop's original cosmetic art (web/public/cosmetics). Run: python3 scripts/cosmetics/make_art.py web/public/cosmetics
import math, os, sys
OUT = sys.argv[1]
C = 60
def pt(r, deg, cx=C, cy=C):
    a = math.radians(deg - 90)
    return (round(cx + r * math.cos(a), 2), round(cy + r * math.sin(a), 2))

BASE_CSS = """
.spin{transform-box:view-box;transform-origin:60px 60px;animation:spin 14s linear infinite}
.spin-r{transform-box:view-box;transform-origin:60px 60px;animation:spin 18s linear infinite reverse}
.bob{transform-box:fill-box;transform-origin:center;animation:bob 3s ease-in-out infinite}
.tw{transform-box:fill-box;transform-origin:center;animation:tw 2.4s ease-in-out infinite}
.pulse{transform-box:view-box;transform-origin:60px 60px;animation:pulse 2.8s ease-in-out infinite}
.sway{transform-box:fill-box;animation:sway 3.2s ease-in-out infinite}
.fall{animation:fall 6s linear infinite}
.rise{animation:rise 5s linear infinite}
.flick{transform-box:fill-box;transform-origin:50% 100%;animation:flick 1.1s ease-in-out infinite alternate}
@keyframes spin{to{transform:rotate(360deg)}}
@keyframes bob{50%{transform:translateY(-3px)}}
@keyframes tw{0%,100%{opacity:1;transform:scale(1)}50%{opacity:.25;transform:scale(.6)}}
@keyframes pulse{50%{transform:scale(1.04);opacity:.75}}
@keyframes sway{50%{transform:rotate(var(--s,6deg))}}
@keyframes fall{0%{transform:translate(0,-14px);opacity:0}15%{opacity:1}100%{transform:translate(-10px,60px);opacity:0}}
@keyframes rise{0%{transform:translateY(16px);opacity:0}20%{opacity:.9}100%{transform:translateY(-70px);opacity:0}}
@keyframes flick{to{transform:scaleY(1.12) skewX(-3deg)}}
@media (prefers-reduced-motion:reduce){*{animation:none!important}}
"""

def svg(body, vb="0 0 120 120", extra_css="", attrs=""):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}" {attrs}>'
            f'<style>{BASE_CSS}{extra_css}</style>{body}</svg>\n')

def d(i, step=0.3):  # stagger delay
    return f'style="animation-delay:-{round(i*step,2)}s"'

def flower(x, y, r, petal, center, n=5, rot=0):
    s = ""
    for k in range(n):
        a = rot + k * 360 / n
        px, py = pt(r * 0.55, a, x, y)
        s += f'<ellipse cx="{px}" cy="{py}" rx="{r*0.42:.2f}" ry="{r*0.6:.2f}" fill="{petal}" transform="rotate({a} {px} {py})"/>'
    return s + f'<circle cx="{x}" cy="{y}" r="{r*0.3:.2f}" fill="{center}"/>'

def leaf(x, y, size, ang, fill):
    return (f'<path d="M0 0 C {size*0.5} {-size*0.45} {size} {-size*0.2} {size*1.2} 0 C {size} {size*0.2} {size*0.5} {size*0.45} 0 0Z" '
            f'fill="{fill}" transform="translate({x} {y}) rotate({ang})"/>')

def star(x, y, r, fill, pts=5, inner=0.45):
    p = []
    for k in range(pts * 2):
        rr = r if k % 2 == 0 else r * inner
        p.append("%s,%s" % pt(rr, k * 180 / pts, x, y))
    return f'<polygon points="{" ".join(p)}" fill="{fill}"/>'

def sparkle(x, y, r, fill):
    return f'<path d="M{x} {y-r} Q{x} {y} {x+r} {y} Q{x} {y} {x} {y+r} Q{x} {y} {x-r} {y} Q{x} {y} {x} {y-r}Z" fill="{fill}"/>'

def ring(r, stroke, w, extra=""):
    return f'<circle cx="60" cy="60" r="{r}" fill="none" stroke="{stroke}" stroke-width="{w}" {extra}/>'

D = {}

# ---------- Night Garden ----------
b = ring(53, "#3f6b4a", 2.2)
for i, a in enumerate(range(0, 360, 30)):
    x, y = pt(53, a + 15); b += leaf(x, y, 7, a + 15 + (40 if i % 2 else -140), "#5d9c6a")
for i, a in enumerate([200, 235, 270, 305, 20, 55]):
    x, y = pt(53, a)
    b += f'<g class="tw" {d(i,0.45)}>{flower(x, y, 7.5, "#f5f3ff", "#fde68a", rot=a)}</g>'
D["moonflower-wreath"] = svg(b)

b = '<defs><radialGradient id="g"><stop offset="0" stop-color="#fef9c3"/><stop offset=".4" stop-color="#facc15"/><stop offset="1" stop-color="#facc1500"/></radialGradient></defs>'
b += '<path d="' + " ".join(("M" if k == 0 else "L") + "%s %s" % pt(53 + 2.2 * math.sin(k * 0.8), k * 4) for k in range(91)) + '" fill="none" stroke="#2f5d3a" stroke-width="2"/>'
for i in range(11):
    x, y = pt(53 + (4 if i % 2 else -3), i * 33 + 8)
    b += f'<circle class="tw" {d(i,0.37)} cx="{x}" cy="{y}" r="4.2" fill="url(#g)"/>'
D["firefly-ring"] = svg(b)

def mushroom(x, y, s, cap):
    return (f'<g transform="translate({x} {y}) scale({s})"><g class="bob"><rect x="-3" y="-2" width="6" height="10" rx="2.5" fill="#fff7ed"/>'
            f'<path d="M-10 0 Q-10 -11 0 -11 Q10 -11 10 0Z" fill="{cap}"/>'
            f'<circle cx="-4" cy="-6" r="1.6" fill="#fff"/><circle cx="3.5" cy="-7.5" r="1.3" fill="#fff"/><circle cx="5" cy="-3" r="1.1" fill="#fff"/></g></g>')
b = '<path d="M22 100 Q60 122 98 100" fill="none" stroke="#4d7c3f" stroke-width="5" stroke-linecap="round"/>'
b += leaf(30, 101, 8, 200, "#65a30d") + leaf(88, 102, 8, -20, "#65a30d") + leaf(60, 110, 7, 250, "#4d7c0f")
b += mushroom(37, 101, 1.15, "#dc2626") + mushroom(80, 101, 0.95, "#ea580c").replace('class="bob"', f'class="bob" {d(3)}') + mushroom(58, 108, 0.75, "#b91c1c").replace('class="bob"', f'class="bob" {d(5)}')
D["mushroom-patch"] = svg(b)

b = '<path d="M14 52 Q60 -6 106 52" fill="none" stroke="#365314" stroke-width="2"/>'
for i, t in enumerate([i / 12 for i in range(13)]):
    x = (1 - t) ** 2 * 14 + 2 * (1 - t) * t * 60 + t * t * 106
    y = (1 - t) ** 2 * 52 + 2 * (1 - t) * t * -6 + t * t * 52
    ang = -90 + (t - 0.5) * 140 + (55 if i % 2 else -55)
    b += f'<g class="sway" style="--s:{4 if i%2 else -4}deg;animation-delay:-{i*0.25}s;transform-origin:{x:.1f}px {y:.1f}px">{leaf(round(x,1), round(y,1), 9, ang, "#4d7c0f" if i % 2 else "#84cc16")}</g>'
D["ivy-crown"] = svg(b)

# ---------- Starfall ----------
b = ring(56, "#a5b4fc", 1, 'stroke-dasharray="2 4" opacity=".8"')
b += f'<g class="spin"><circle cx="{pt(56,40)[0]}" cy="{pt(56,40)[1]}" r="6" fill="#e0e7ff"/><circle cx="{pt(56,40)[0]-2}" cy="{pt(56,40)[1]-1.5}" r="1.4" fill="#c7d2fe"/>'
b += f'<circle cx="{pt(56,220)[0]}" cy="{pt(56,220)[1]}" r="4" fill="#fbcfe8"/></g>'
b += ring(50, "#818cf8", 1.2, 'opacity=".5"')
D["orbiting-moons"] = svg(b)

stars = [pt(55, a) for a in (300, 330, 0, 25, 55, 80)]
b = '<polyline points="' + " ".join("%s,%s" % s for s in stars) + '" fill="none" stroke="#bae6fd" stroke-width=".8" opacity=".7"/>'
for i, (x, y) in enumerate(stars):
    b += f'<g class="tw" {d(i,0.4)}>{sparkle(x, y, 4.5 if i % 2 else 3.2, "#f0f9ff")}</g>'
for i, a in enumerate((140, 190, 230)):
    x, y = pt(57, a); b += f'<circle class="tw" {d(i+3,0.4)} cx="{x}" cy="{y}" r="1.3" fill="#e0f2fe"/>'
D["constellation"] = svg(b)

b = '<defs><linearGradient id="m" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fef3c7"/><stop offset="1" stop-color="#fbbf24"/></linearGradient></defs>'
b += '<g class="bob"><path d="M26 6 A24 24 0 1 0 50 40 A18 18 0 1 1 26 6Z" fill="url(#m)" transform="translate(0 2)"/></g>'
for i, (x, y, r) in enumerate([(98, 18, 4), (106, 40, 2.6), (86, 8, 2), (12, 62, 2.4)]):
    b += f'<g class="tw" {d(i,0.5)}>{sparkle(x, y, r, "#fde68a")}</g>'
D["crescent-moon"] = svg(b)

b = '<defs><linearGradient id="t" gradientUnits="userSpaceOnUse" x1="60" y1="4" x2="10" y2="40"><stop offset="0" stop-color="#e0f2fe"/><stop offset="1" stop-color="#38bdf800"/></linearGradient></defs>'
x0, y0 = pt(55, 0)
arc = f'M{x0} {y0} A55 55 0 0 0 {pt(55,-75)[0]} {pt(55,-75)[1]}'
b += f'<g class="spin" style="animation-duration:6s"><path d="{arc}" fill="none" stroke="url(#t)" stroke-width="4" stroke-linecap="round"/><circle cx="{x0}" cy="{y0}" r="4.5" fill="#f0f9ff"/><circle cx="{x0}" cy="{y0}" r="8" fill="#7dd3fc" opacity=".35"/></g>'
D["comet-trail"] = svg(b)

# ---------- Ocean Drift ----------
b = ""
for i in range(9):
    x = [8, 14, 104, 110, 18, 100, 6, 112, 60][i]
    y = 95 - (i % 3) * 8
    r = [3, 2, 3.5, 2.2, 1.8, 2.8, 2.4, 1.6, 2][i]
    b += f'<circle class="rise" style="animation-delay:-{i*0.6}s" cx="{x}" cy="{y}" r="{r}" fill="#e0f2fe55" stroke="#bae6fd" stroke-width=".8"/>'
b += ring(54, "#7dd3fc", 1.2, 'opacity=".55"')
D["bubble-ring"] = svg(b)

wave = " ".join(("M" if k == 0 else "L") + "%s %s" % pt(54 + 2.6 * math.sin(k * math.radians(3) * 12), k * 3) for k in range(121))
b = '<defs><linearGradient id="w" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#22d3ee"/><stop offset=".5" stop-color="#3b82f6"/><stop offset="1" stop-color="#a5f3fc"/></linearGradient></defs>'
b += f'<g class="spin" style="animation-duration:20s"><path d="{wave}Z" fill="none" stroke="url(#w)" stroke-width="3"/></g>'
b += f'<g class="spin-r"><path d="{wave}Z" fill="none" stroke="#e0f2fe" stroke-width="1" opacity=".6" transform="rotate(7 60 60)"/></g>'
D["wave-ring"] = svg(b)

def coral(x, y, s, col, flip=1):
    return (f'<g transform="translate({x} {y}) scale({s*flip} {s})" fill="none" stroke="{col}" stroke-width="3.2" stroke-linecap="round">'
            '<path d="M0 0 V-14 M0 -8 L-6 -14 V-20 M0 -12 L5 -18 V-24 M-6 -16 L-10 -20"/></g>')
b = coral(36, 112, 1.1, "#fb7185") + coral(84, 112, 1.0, "#f97316", -1) + coral(60, 116, 0.8, "#f472b6")
b += '<path d="M24 112 Q60 104 96 112" fill="none" stroke="#fcd34d" stroke-width="3" stroke-linecap="round" opacity=".8"/>'
for i, (x, y) in enumerate([(30, 84), (92, 86), (48, 96)]):
    b += f'<circle class="rise" style="animation-delay:-{i*1.4}s" cx="{x}" cy="{y}" r="1.8" fill="none" stroke="#bae6fd"/>'
D["coral-reef"] = svg(b)

def koi(a, col, spot):
    x, y = pt(55, a)
    return (f'<g transform="translate({x} {y}) rotate({a+90}) scale(1.5)"><path d="M-9 0 Q0 -5 8 0 Q0 5 -9 0Z" fill="{col}"/>'
            f'<path d="M-8 0 L-14 -4 L-13 0 L-14 4Z" fill="{col}"/><circle cx="2" cy="-1" r="1.6" fill="{spot}"/><path d="M-1 2 L-4 6" stroke="{col}" stroke-width="1.5"/></g>')
b = ring(55, "#38bdf8", 6, 'opacity=".12"') + f'<g class="spin" style="animation-duration:16s">{koi(0,"#fff7ed","#ef4444")}{koi(180,"#f97316","#fff")}</g>'
D["koi-pond"] = svg(b)

# ---------- Critters ----------
def ears(shape_l, inner_l, col, inner, extra=""):
    def m(p): return p  # mirrored via transform
    return (f'<g class="sway" style="--s:-6deg;transform-origin:30px 30px"><path d="{shape_l}" fill="{col}"/><path d="{inner_l}" fill="{inner}"/></g>'
            f'<g transform="translate(120 0) scale(-1 1)"><g class="sway" style="--s:-6deg;transform-origin:30px 30px;animation-delay:-1.4s"><path d="{shape_l}" fill="{col}"/><path d="{inner_l}" fill="{inner}"/></g></g>{extra}')
D["cat-ears"] = svg(ears("M18 34 L22 2 L46 16Z", "M23 29 L25 10 L39 18Z", "#3f3f46", "#f9a8d4"))
D["fox-ears"] = svg(ears("M16 36 L18 2 L48 18Z", "M22 30 L22 11 L38 20Z", "#f97316", "#fff7ed", ""
    ).replace('fill="#f97316"/>', 'fill="#f97316"/><path d="M18 2 L20 10 L24 8Z" fill="#292524"/>'))
D["bunny-ears"] = svg("<g transform=\"translate(0 20)\">" + ears("M30 22 C20 -10 26 -20 34 -18 C42 -16 44 0 40 20Z", "M33 18 C27 -4 30 -12 34 -11 C38 -10 39 2 37 18Z", "#f5f5f4", "#fbcfe8") + "</g>")
D["bear-ears"] = svg(ears("M28 22 m-13 0 a13 13 0 1 0 26 0 a13 13 0 1 0 -26 0", "M28 22 m-6.5 0 a6.5 6.5 0 1 0 13 0 a6.5 6.5 0 1 0 -13 0", "#92400e", "#fcd9b6"))

# ---------- Seasons ----------
b = '<path d="M120 6 Q90 10 74 4 M96 9 Q88 22 72 26 M108 7 Q112 24 104 38" fill="none" stroke="#57534e" stroke-width="2.6" stroke-linecap="round"/>'
for i, (x, y, r) in enumerate([(76, 5, 6), (90, 9, 5), (74, 25, 5.5), (86, 19, 4), (104, 37, 5.5), (110, 22, 4.5), (100, 6, 4)]):
    b += f'<g class="tw" style="animation-duration:4s;animation-delay:-{i*0.6}s">{flower(x, y, r, "#fbcfe8", "#db2777", rot=i*13)}</g>'
for i, x in enumerate([86, 98, 70, 108]):
    b += f'<ellipse class="fall" style="animation-delay:-{i*1.5}s" cx="{x}" cy="{30+i*6}" rx="2.2" ry="1.4" fill="#f9a8d4"/>'
D["cherry-blossom"] = svg(b)

def maple(x, y, s, col, rot):
    return (f'<path d="M0 -8 L2 -3 L7 -5 L5 0 L8 2 L2 3 L1 8 L-1 8 L-2 3 L-8 2 L-5 0 L-7 -5 L-2 -3Z" fill="{col}" transform="translate({x} {y}) rotate({rot}) scale({s})"/>')
b = ""
cols = ["#ea580c", "#dc2626", "#f59e0b", "#b45309"]
for i, a in enumerate(range(150, 330, 22)):
    x, y = pt(54, a); b += maple(x, y, 1.1, cols[i % 4], a)
for i, x in enumerate([70, 92, 100]):
    b += f'<g class="fall" style="animation-delay:-{i*2}s">{maple(x, 8 + i*8, .7, cols[i], i*40)}</g>'
D["autumn-leaves"] = svg(b)

def flake(x, y, r, col):
    s = f'<g transform="translate({x} {y})" stroke="{col}" stroke-width="1.3" stroke-linecap="round">'
    for k in range(6):
        s += f'<g transform="rotate({k*60})"><path d="M0 0 V{-r} M0 {-r*0.6} L{-r*0.3} {-r*0.85} M0 {-r*0.6} L{r*0.3} {-r*0.85}"/></g>'
    return s + "</g>"
b = ""
for i, a in enumerate([-60, -36, -12, 12, 36, 60]):
    x, y = pt(54, a)
    b += f'<g class="tw" style="animation-duration:3.4s;animation-delay:-{i*0.5}s">{flake(x, y, 7 if i in (2,3) else 5, "#e0f2fe")}</g>'
b += f'<path d="M{pt(54,-75)[0]} {pt(54,-75)[1]} A54 54 0 0 1 {pt(54,75)[0]} {pt(54,75)[1]}" fill="none" stroke="#bae6fd" stroke-width="1.5" opacity=".6"/>'
D["snow-crown"] = svg(b)

b = '<g class="spin" style="animation-duration:30s">'
for k in range(24):
    x, y = pt(55, k * 15)
    b += f'<ellipse cx="{x}" cy="{y}" rx="3.2" ry="7" fill="{"#facc15" if k%2 else "#f59e0b"}" transform="rotate({k*15} {x} {y})"/>'
b += "</g>"
D["sunny-petals"] = svg(b)

# ---------- Arcade ----------
HEART = ["01100110", "11111111", "11111111", "01111110", "00111100", "00011000"]
def pixheart(x, y, px, col):
    s = f'<g transform="translate({x} {y})" fill="{col}">'
    for r, row in enumerate(HEART):
        for c, ch in enumerate(row):
            if ch == "1": s += f'<rect x="{c*px}" y="{r*px}" width="{px}" height="{px}"/>'
    return s + "</g>"
b = ""
for i, (x, y, p, c) in enumerate([(86, 4, 3, "#f43f5e"), (102, 28, 2.2, "#fb7185"), (72, 2, 1.8, "#fda4af")]):
    b += f'<g class="bob" {d(i,0.8)}>{pixheart(x, y, p, c)}</g>'
D["pixel-hearts"] = svg(b, attrs='shape-rendering="crispEdges"')

b = '<defs><filter id="glow" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="2.2" result="b"/><feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter></defs>'
b += f'<g class="pulse" filter="url(#glow)">{ring(54, "#f0abfc", 2.2)}{ring(57.5, "#22d3ee", 1.4)}</g>'
D["neon-ring"] = svg(b)

segs = ""
for k in range(12):
    a0, a1 = k * 30 + 3, k * 30 + 22
    p0, p1 = pt(54, a0), pt(54, a1)
    segs += f'M{p0[0]} {p0[1]} A54 54 0 0 1 {p1[0]} {p1[1]} '
b = (f'<style>.gl{{animation:gl 1.8s steps(2) infinite}}@keyframes gl{{0%,70%{{transform:translate(0,0)}}80%{{transform:translate(2px,-1px)}}90%{{transform:translate(-2px,1px)}}}}</style>'
     f'<path class="gl" d="{segs}" fill="none" stroke="#ef4444" stroke-width="3" opacity=".8"/>'
     f'<path class="gl" style="animation-delay:-.9s" d="{segs}" fill="none" stroke="#22d3ee" stroke-width="3" opacity=".8"/>'
     f'<path d="{segs}" fill="none" stroke="#f8fafc" stroke-width="2.2" transform="rotate(0 60 60)"/>')
D["glitch-ring"] = svg(b)

b = '<g class="spin" style="animation-duration:8s">'
for k in range(5):
    x, y = pt(55, k * 72)
    b += f'<g transform="translate({x} {y})"><circle r="5.5" fill="#fbbf24" stroke="#b45309" stroke-width="1.2"/><rect x="-1" y="-3" width="2" height="6" fill="#b45309"/></g>'
b += "</g>"
D["coin-orbit"] = svg(b)

# ---------- Phoenix Rising ----------
b = '<defs><linearGradient id="f" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#dc2626"/><stop offset=".55" stop-color="#f97316"/><stop offset="1" stop-color="#fde047"/></linearGradient></defs>'
for i, a in enumerate([-50, -25, 0, 25, 50]):
    x, y = pt(52, a); h = 22 if a == 0 else (17 if abs(a) == 25 else 12)
    b += (f'<g transform="translate({x} {y}) rotate({a})"><path class="flick" style="animation-delay:-{i*0.23}s" '
          f'd="M-6 4 Q-8 {-h*0.4} 0 {-h} Q2 {-h*0.5} 6 {-h*0.6} Q8 {-h*0.2} 6 4Z" fill="url(#f)"/></g>')
D["flame-crown"] = svg(b)

# ---------- Nameplates (300 x 44) ----------
NP = {}
def plate(body, defs=""):
    return svg(f"<defs>{defs}</defs>{body}", vb="0 0 300 44", attrs='preserveAspectRatio="xMidYMid slice"')
import random
random.seed(7)
b = '<rect width="300" height="44" fill="url(#bg)"/>'
for i in range(26):
    b += f'<circle class="tw" style="animation-delay:-{random.random()*2.4:.2f}s" cx="{random.randint(4,296)}" cy="{random.randint(3,41)}" r="{random.choice([0.6,0.9,1.2])}" fill="#e0e7ff"/>'
NP["starry-night"] = plate(b, '<linearGradient id="bg" x1="0" x2="1"><stop offset="0" stop-color="#1e1b4b" stop-opacity=".85"/><stop offset="1" stop-color="#312e81" stop-opacity=".15"/></linearGradient>')

b = '<rect width="300" height="44" fill="url(#bg)"/>'
for i in range(14):
    b += f'<ellipse class="fall" style="animation-delay:-{random.random()*6:.2f}s;animation-duration:7s" cx="{random.randint(10,300)}" cy="{random.randint(-6,10)}" rx="2.4" ry="1.5" fill="#f9a8d4" opacity=".9"/>'
NP["sakura-breeze"] = plate(b, '<linearGradient id="bg" x1="0" x2="1"><stop offset="0" stop-color="#fbcfe8" stop-opacity=".55"/><stop offset="1" stop-color="#fce7f3" stop-opacity=".05"/></linearGradient>')

b = '<rect width="300" height="44" fill="url(#bg)"/><circle cx="250" cy="44" r="22" fill="url(#sun)"/>'
for k in range(7):
    y = 30 + k * 2.2
    b += f'<line x1="0" x2="300" y1="{y}" y2="{y}" stroke="#f0abfc" stroke-width=".5" opacity="{.25+k*.08:.2f}"/>'
for k in range(-6, 16):
    b += f'<line x1="{150+k*20}" y1="30" x2="{150+k*45}" y2="44" stroke="#f0abfc" stroke-width=".5" opacity=".45"/>'
NP["synthwave"] = plate(b, '<linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#4c1d95" stop-opacity=".7"/><stop offset="1" stop-color="#be185d" stop-opacity=".45"/></linearGradient><linearGradient id="sun" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fde047"/><stop offset="1" stop-color="#f472b6"/></linearGradient>')

wave = lambda y, amp, ph: "M0 44 " + " ".join(f"L{x} {y + amp*math.sin(x/18+ph):.1f}" for x in range(0, 301, 6)) + " L300 44Z"
b = f'<rect width="300" height="44" fill="url(#bg)"/><g class="bob" style="animation-duration:4s"><path d="{wave(30,3,0)}" fill="#0e7490" opacity=".45"/></g><g class="bob" style="animation-duration:5s;animation-delay:-2s"><path d="{wave(36,2.5,2)}" fill="#155e75" opacity=".55"/></g>'
NP["tide-pool"] = plate(b, '<linearGradient id="bg" x1="0" x2="1"><stop offset="0" stop-color="#22d3ee" stop-opacity=".35"/><stop offset="1" stop-color="#0284c7" stop-opacity=".1"/></linearGradient>')

b = '<rect width="300" height="44" fill="url(#bg)"/>'
for i in range(9):
    b += f'<g class="fall" style="animation-delay:-{i*0.7:.1f}s;animation-duration:6.5s">{maple(random.randint(20,300), random.randint(-4,8), .6, random.choice(cols), random.randint(0,90))}</g>'
NP["autumn-path"] = plate(b, '<linearGradient id="bg" x1="0" x2="1"><stop offset="0" stop-color="#c2410c" stop-opacity=".5"/><stop offset="1" stop-color="#facc15" stop-opacity=".08"/></linearGradient>')

b = ('<rect width="300" height="44" fill="#0f172a" opacity=".45"/>'
     '<g><path d="M0 28 C60 6 110 40 170 18 S260 8 300 22 V44 H0Z" fill="url(#a1)" opacity=".7"><animateTransform attributeName="transform" type="translate" values="0 0;-12 2;0 0" dur="7s" repeatCount="indefinite"/></path>'
     '<path d="M0 34 C70 18 130 44 190 26 S270 20 300 30 V44 H0Z" fill="url(#a2)" opacity=".55"><animateTransform attributeName="transform" type="translate" values="0 0;10 -2;0 0" dur="9s" repeatCount="indefinite"/></path></g>')
NP["aurora-band"] = plate(b, '<linearGradient id="a1" x1="0" x2="1"><stop offset="0" stop-color="#34d399"/><stop offset=".5" stop-color="#22d3ee"/><stop offset="1" stop-color="#a78bfa"/></linearGradient><linearGradient id="a2" x1="1" x2="0"><stop offset="0" stop-color="#4ade80"/><stop offset="1" stop-color="#818cf8"/></linearGradient>')

# ---------- Profile effects (300 x 400) ----------
FX = {}
FXCSS = ("@keyframes drop{0%{transform:translate(0,-30px) rotate(0)}100%{transform:translate(-40px,440px) rotate(540deg)}}"
         "@keyframes up{0%{transform:translateY(30px);opacity:0}15%{opacity:.9}100%{transform:translateY(-430px);opacity:0}}"
         "@keyframes shoot{0%,70%{transform:translate(0,0);opacity:0}72%{opacity:1}90%{transform:translate(-180px,120px);opacity:0}100%{opacity:0}}"
         ".drop{transform-box:fill-box;animation:drop 9s linear infinite}.up{animation:up 8s linear infinite}.shoot{animation:shoot 7s ease-out infinite}")
def fx(body):
    return svg(body, vb="0 0 300 400", extra_css=FXCSS, attrs='preserveAspectRatio="xMidYMid slice"')
b = ""
for i in range(16):
    b += f'<ellipse class="drop" style="animation-delay:-{random.random()*9:.2f}s;animation-duration:{random.uniform(7,11):.1f}s" cx="{random.randint(10,330)}" cy="-10" rx="5" ry="3" fill="{random.choice(["#fbcfe8","#f9a8d4","#fce7f3"])}"/>'
FX["falling-petals"] = fx(b)
b = ""
for i in range(14):
    b += f'<circle class="up" style="animation-delay:-{random.random()*8:.2f}s;animation-duration:{random.uniform(6,10):.1f}s" cx="{random.randint(10,290)}" cy="400" r="{random.randint(3,9)}" fill="#e0f2fe33" stroke="#bae6fd" stroke-width="1.2"/>'
FX["rising-bubbles"] = fx(b)
b = ""
for i in range(5):
    x, y = random.randint(140, 320), random.randint(-10, 160)
    b += (f'<g class="shoot" style="animation-delay:-{i*1.4:.1f}s"><line x1="{x}" y1="{y}" x2="{x+40}" y2="{y-27}" stroke="url(#tr)" stroke-width="2" stroke-linecap="round"/><circle cx="{x}" cy="{y}" r="2.2" fill="#fff"/></g>')
for i in range(20):
    b += f'<circle class="tw" style="animation-delay:-{random.random()*2.4:.2f}s" cx="{random.randint(0,300)}" cy="{random.randint(0,400)}" r="1" fill="#e0e7ff"/>'
FX["shooting-stars"] = fx('<defs><linearGradient id="tr" x1="0" x2="1" y1="1" y2="0"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#fff0"/></linearGradient></defs>' + b)
b = ""
for i in range(22):
    c = random.choice(["#f43f5e", "#facc15", "#22d3ee", "#a78bfa", "#4ade80"])
    b += f'<rect class="drop" style="animation-delay:-{random.random()*9:.2f}s;animation-duration:{random.uniform(6,9):.1f}s" x="{random.randint(10,330)}" y="-10" width="6" height="6" fill="{c}"/>'
FX["pixel-confetti"] = fx(b)

# ---------- Collection banners (600 x 120) ----------
BN = {}
def banner(bg1, bg2, deco):
    return svg(f'<defs><linearGradient id="bb" x1="0" x2="1" y1="0" y2="1"><stop offset="0" stop-color="{bg1}"/><stop offset="1" stop-color="{bg2}"/></linearGradient></defs><rect width="600" height="120" fill="url(#bb)"/>{deco}',
               vb="0 0 600 120", attrs='preserveAspectRatio="xMidYMid slice"')
def scatter(fn, n, seed):
    random.seed(seed); return "".join(fn(random.randint(200, 590), random.randint(5, 115), random.uniform(.6, 1.6), i) for i in range(n))
BN["night-garden"] = banner("#052e16", "#14532d", scatter(lambda x, y, s, i: f'<g class="tw" style="animation-delay:-{i*0.3:.1f}s">{flower(x, y, 6*s, "#f5f3ff", "#fde68a")}</g>' if i % 3 else f'<circle class="tw" style="animation-delay:-{i*0.3:.1f}s" cx="{x}" cy="{y}" r="{3*s:.1f}" fill="#facc15"/>', 22, 1))
BN["starfall"] = banner("#1e1b4b", "#0f172a", scatter(lambda x, y, s, i: f'<g class="tw" style="animation-delay:-{i*0.2:.1f}s">{sparkle(x, y, 4*s, "#e0e7ff")}</g>', 30, 2))
BN["ocean-drift"] = banner("#0c4a6e", "#0e7490", scatter(lambda x, y, s, i: f'<circle class="rise" style="animation-delay:-{i*0.4:.1f}s" cx="{x}" cy="{y}" r="{5*s:.1f}" fill="none" stroke="#bae6fd"/>', 20, 3))
BN["critters"] = banner("#78350f", "#c2410c", scatter(lambda x, y, s, i: f'<g transform="translate({x} {y}) scale({s:.2f})"><g class="bob" style="animation-delay:-{i*0.3:.1f}s"><circle r="7" fill="#fed7aa"/><circle cx="-6" cy="-6" r="3.5" fill="#fed7aa"/><circle cx="6" cy="-6" r="3.5" fill="#fed7aa"/></g></g>', 12, 4))
BN["seasons"] = banner("#831843", "#b45309", scatter(lambda x, y, s, i: maple(x, y, s, cols[i % 4], i * 37) if i % 2 else flower(x, y, 6*s, "#fbcfe8", "#db2777"), 24, 5))
BN["arcade"] = banner("#2e1065", "#701a75", scatter(lambda x, y, s, i: pixheart(x, y, round(2*s), random.choice(["#f43f5e", "#22d3ee", "#facc15"])), 16, 6))
BN["phoenix-rising"] = banner("#7c2d12", "#dc2626", scatter(lambda x, y, s, i: f'<circle class="rise" style="animation-delay:-{i*0.3:.1f}s" cx="{x}" cy="{y}" r="{2.5*s:.1f}" fill="#fdba74"/>', 26, 7))
BN["phoenix-basics"] = banner("#334155", "#475569", scatter(lambda x, y, s, i: f'<circle cx="{x}" cy="{y}" r="{12*s:.1f}" fill="none" stroke="#cbd5e1" stroke-width="1.5" opacity=".4"/>', 14, 8))

for sub, dct in (("decorations", D), ("nameplates", NP), ("effects", FX), ("banners", BN)):
    os.makedirs(os.path.join(OUT, sub), exist_ok=True)
    for k, v in dct.items():
        open(os.path.join(OUT, sub, k + ".svg"), "w").write(v)
print({k: len(v) for k, v in (("deco", D), ("np", NP), ("fx", FX), ("bn", BN))})
