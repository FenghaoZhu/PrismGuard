"""Draws PrismGuard's icon, crates/app/assets/prismguard.svg, by tracing light through a glass prism.

The physics is real; only the sizes are chosen for a picture:
- The glass is Schott SF11 (a dense flint used for dispersion prisms); its refractive index for each wavelength comes
  from the Sellmeier formula with Schott's published coefficients.
- The prism's cross-section is an equilateral triangle (60 degrees at the apex).
- A white beam of finite width hits the left face. For every wavelength, both edges of the beam are refracted with the
  vector form of Snell's law at the left face, cross the glass, and are refracted again at the right face. The band
  each wavelength fills is drawn in its colour, and the bands are added like light (screen blending in an isolated
  group): where they overlap near the prism they mix back towards white, further out they separate into the spectrum.
  Red is bent least and violet most, with the spacing the glass really gives (blue spreads more than red).
- The left face also reflects part of the beam. Its strength is the Fresnel reflectance for unpolarised light at that
  angle, and it leaves at the angle of incidence.
- The prism is drawn as a glass solid seen a little from the upper left: its front face and its lit left face, and the
  beam travels in the plane of the front face.

Run with the project's uv environment: .venv/Scripts/python.exe -I tools/icon.py
"""
import math
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "crates" / "app" / "assets" / "prismguard.svg"

# Schott SF11, Sellmeier coefficients (wavelength in micrometres)
B = (1.73759695, 0.313747346, 1.89878101)
C = (0.013188707, 0.0623068142, 155.23629)


def index(nm):
    l2 = (nm / 1000) ** 2
    return math.sqrt(1 + sum(b * l2 / (l2 - c) for b, c in zip(B, C)))


def colour(nm):
    """Approximate sRGB of a spectral colour (after Dan Bruton's widely used approximation), full brightness"""
    if nm < 440:
        r, g, b = -(nm - 440) / (440 - 380), 0.0, 1.0
    elif nm < 490:
        r, g, b = 0.0, (nm - 440) / (490 - 440), 1.0
    elif nm < 510:
        r, g, b = 0.0, 1.0, -(nm - 510) / (510 - 490)
    elif nm < 580:
        r, g, b = (nm - 510) / (580 - 510), 1.0, 0.0
    elif nm < 645:
        r, g, b = 1.0, -(nm - 645) / (645 - 580), 0.0
    else:
        r, g, b = 1.0, 0.0, 0.0
    # the eye's sensitivity falls off at both ends
    f = 0.35 + 0.65 * (nm - 380) / 40 if nm < 420 else (0.35 + 0.65 * (750 - nm) / 50 if nm > 700 else 1.0)
    g8 = lambda v: round(255 * (max(v, 0) * f) ** 0.8)
    return "#%02X%02X%02X" % (g8(r), g8(g), g8(b))


# ---- vectors (SVG coordinates: y grows downwards) ----
def add(a, b):
    return (a[0] + b[0], a[1] + b[1])


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1])


def mul(a, k):
    return (a[0] * k, a[1] * k)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1]


def unit(a):
    n = math.hypot(*a)
    return (a[0] / n, a[1] / n)


def refract(d, n, n1, n2):
    """Snell's law, vector form: d the unit direction, n the unit normal facing against d; None on total reflection"""
    cos_i = -dot(n, d)
    r = n1 / n2
    k = 1 - r * r * (1 - cos_i * cos_i)
    if k < 0:
        return None
    return unit(add(mul(d, r), mul(n, r * cos_i - math.sqrt(k))))


def reflect(d, n):
    return sub(d, mul(n, 2 * dot(d, n)))


def fresnel(cos_i, n1, n2):
    """Reflectance for unpolarised light"""
    sin_t = n1 / n2 * math.sqrt(max(0, 1 - cos_i * cos_i))
    cos_t = math.sqrt(max(0, 1 - sin_t * sin_t))
    rs = ((n1 * cos_i - n2 * cos_t) / (n1 * cos_i + n2 * cos_t)) ** 2
    rp = ((n1 * cos_t - n2 * cos_i) / (n1 * cos_t + n2 * cos_i)) ** 2
    return (rs + rp) / 2


def hit(p, d, a, b):
    """Where the ray p + t d meets the segment a-b (t > 0), or None"""
    e = sub(b, a)
    den = d[0] * e[1] - d[1] * e[0]
    if abs(den) < 1e-12:
        return None
    w = sub(a, p)
    t = (w[0] * e[1] - w[1] * e[0]) / den
    s = (w[0] * d[1] - w[1] * d[0]) / den
    return add(p, mul(d, t)) if t > 1e-9 and -1e-9 <= s <= 1 + 1e-9 else None


def outward(a, b, inside):
    """Unit normal of the face a-b pointing away from the point `inside`"""
    e = sub(b, a)
    n = unit((e[1], -e[0]))
    return n if dot(n, sub(a, inside)) > 0 else mul(n, -1)


def to_box(p, d, lo=6, hi=250):
    """Where the ray leaves the square of the picture"""
    ts = []
    for k in (0, 1):
        if d[k] > 1e-9:
            ts.append((hi - p[k]) / d[k])
        elif d[k] < -1e-9:
            ts.append((lo - p[k]) / d[k])
    return add(p, mul(d, min(ts)))


def f(v):
    return f"{v:.2f}".rstrip("0").rstrip(".")


def pts(*ps):
    return " ".join(f"{f(x)},{f(y)}" for x, y in ps)


# ---- the scene ----
SIDE = 136.0
A = (112.0, 58.0)  # apex
Bl = (A[0] - SIDE / 2, A[1] + SIDE * math.sqrt(3) / 2)  # base, left
Cr = (A[0] + SIDE / 2, Bl[1])  # base, right
MID = ((A[0] + Bl[0] + Cr[0]) / 3, (A[1] + Bl[1] + Cr[1]) / 3)
DEPTH = (-24.0, -15.0)  # where the back face lies, seen from the upper left
A2, B2 = add(A, DEPTH), add(Bl, DEPTH)

BEAM_AT = 0.56  # where the beam's middle meets the left face, from the apex down
BEAM_W = 8.0
INCIDENCE = 60.0  # degrees from the left face's normal
WAVES = list(range(400, 701, 12))

n_left = outward(A, Bl, MID)
n_right = outward(A, Cr, MID)
# the beam comes in from the lower left, at INCIDENCE to the normal of the left face
ang = math.radians(INCIDENCE)
inward = mul(n_left, -1)
# rotate the inward normal towards the base, so that the beam climbs as it comes in
d0 = unit((inward[0] * math.cos(ang) + inward[1] * math.sin(ang), -inward[0] * math.sin(ang) + inward[1] * math.cos(ang)))
if d0[1] > 0:
    d0 = unit((inward[0] * math.cos(ang) - inward[1] * math.sin(ang), inward[0] * math.sin(ang) + inward[1] * math.cos(ang)))
across = (-d0[1], d0[0])
centre = add(A, mul(sub(Bl, A), BEAM_AT))
edges = [add(centre, mul(across, s * BEAM_W / 2)) for s in (-1, 1)]


def trace(nm, at):
    n = index(nm)
    t1 = refract(d0, n_left, 1.0, n)
    q = hit(at, t1, A, Cr) or hit(at, t1, Bl, Cr)
    t2 = refract(t1, mul(n_right, -1), n, 1.0)
    return q, t1, t2


rays = {nm: [trace(nm, e) for e in edges] for nm in WAVES}
for nm, rs in rays.items():
    for q, t1, t2 in rs:
        assert t2 is not None, f"{nm} nm is totally reflected"
        assert hit(edges[0], t1, A, Cr) is not None or q is not None


def exit_far(q, t2, length=150):
    end = add(q, mul(t2, length))
    return end if 6 <= end[0] <= 250 and 6 <= end[1] <= 250 else to_box(q, t2)


def deviation(nm):
    _, _, t2 = trace(nm, centre)
    return math.degrees(math.acos(dot(d0, t2)))


# the incoming beam starts at the left edge of the picture
starts = [to_box(e, mul(d0, -1), lo=4) for e in edges]
cos_i = -dot(n_left, d0)
R = fresnel(cos_i, 1.0, index(550))
rd = reflect(d0, n_left)
mid_in = mul(add(edges[0], edges[1]), 0.5)
mid_start = mul(add(starts[0], starts[1]), 0.5)
qs = [rays[nm][k][0] for nm in WAVES for k in (0, 1)]
q_mid = (sum(q[0] for q in qs) / len(qs), sum(q[1] for q in qs) / len(qs))
far = [exit_far(*rays[nm][k][::2]) for nm in WAVES for k in (0, 1)]
far_mid = (sum(e[0] for e in far) / len(far), sum(e[1] for e in far) / len(far))
glint = [add(e, mul(rd, 64)) for e in edges]


def grad(id, a, b, stops):
    w(f'    <linearGradient id="{id}" x1="{f(a[0])}" y1="{f(a[1])}" x2="{f(b[0])}" y2="{f(b[1])}" gradientUnits="userSpaceOnUse">')
    w("      " + "".join(f'<stop offset="{o}" stop-color="{c}" stop-opacity="{op}"/>' for o, c, op in stops))
    w("    </linearGradient>")


svg = []
w = svg.append
w('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">')
w(f"  <!-- PrismGuard: white light through a prism of SF11 glass. Drawn by tools/icon.py from Snell's law and the glass's")
w(f"       Sellmeier dispersion: incidence {INCIDENCE} deg; n = {index(700):.4f} (700 nm) .. {index(400):.4f} (400 nm);")
w(f"       deviation {deviation(700):.1f} deg (red) .. {deviation(400):.1f} deg (violet); Fresnel reflectance at the left face {R:.3f}. -->")
w("  <defs>")
grad("front", A, ((Bl[0] + Cr[0]) / 2, Bl[1]), [(0, "#6A86FF", 0.94), (0.55, "#3D30CC", 0.92), (1, "#1B1564", 0.96)])
grad("lit", A2, Bl, [(0, "#F4FCFF", 1), (0.45, "#A2E4FF", 1), (1, "#4E8BF4", 1)])
grad("beam", mid_start, mid_in, [(0, "#FFFFFF", 0), (0.4, "#FFFFFF", 0.9), (1, "#FFFFFF", 1)])
grad("edge", mid_start, mid_in, [(0, "#0B1030", 0), (0.5, "#0B1030", 0.4), (1, "#0B1030", 0.45)])
grad("glint", mid_in, mul(add(glint[0], glint[1]), 0.5), [(0, "#FFFFFF", round(R, 3)), (1, "#FFFFFF", 0)])
grad("fade", q_mid, far_mid, [(0, "#FFFFFF", 1), (0.55, "#FFFFFF", 1), (1, "#000000", 1)])
w(f'    <radialGradient id="sheen" cx="{f(A[0] - 12)}" cy="{f(A[1] + 42)}" r="72" gradientUnits="userSpaceOnUse">')
w('      <stop offset="0" stop-color="#FFFFFF" stop-opacity="0.28"/><stop offset="1" stop-color="#FFFFFF" stop-opacity="0"/>')
w("    </radialGradient>")
w('    <mask id="out" maskUnits="userSpaceOnUse" x="0" y="0" width="256" height="256"><rect width="256" height="256" fill="url(#fade)"/></mask>')
w('    <filter id="glow" x="-50%" y="-50%" width="200%" height="200%"><feGaussianBlur stdDeviation="3"/></filter>')
w("  </defs>")
# a dark hairline round the solid, so that its pale lit face reads on white
w(f'  <path d="M{pts(A2, A, Cr, Bl, B2)}Z" fill="none" stroke="#141A55" stroke-opacity="0.35" stroke-width="3" stroke-linejoin="round"/>')
# the solid: the lit left face, then the front face
w(f'  <path d="M{pts(A, A2, B2, Bl)}Z" fill="url(#lit)"/>')
w(f'  <path d="M{pts(A, Bl, Cr)}Z" fill="url(#front)"/>')
w(f'  <path d="M{pts(A, Bl, Cr)}Z" fill="url(#sheen)"/>')
# the beam coming in from afar: a soft glow, a faint dark edge for white backgrounds, the light itself
beam = f'M{pts(starts[0], edges[0], edges[1], starts[1])}Z'
w(f'  <path d="{beam}" fill="url(#beam)" opacity="0.55" filter="url(#glow)"/>')
for e, s0 in zip(edges, starts):
    w(f'  <path d="M{pts(s0, e)}" stroke="url(#edge)" stroke-width="1.4" fill="none"/>')
w(f'  <path d="{beam}" fill="url(#beam)"/>')
# the part reflected at the left face (Fresnel reflectance), leaving at the angle it came in
w(f'  <path d="M{pts(edges[0], glint[0], glint[1], edges[1])}Z" fill="url(#glint)"/>')
# inside the glass: every wavelength's band, added like light
w('  <g style="isolation:isolate">')
for nm in WAVES:
    (q0, _, _), (q1, _, _) = rays[nm]
    w(f'    <path d="M{pts(edges[0], q0, q1, edges[1])}Z" fill="{colour(nm)}" opacity="0.42" style="mix-blend-mode:screen"/>')
w("  </g>")
w(f'  <path d="M{pts(edges[0], rays[WAVES[0]][0][0], rays[WAVES[-1]][1][0], edges[1])}Z" fill="#FFFFFF" opacity="0.35" filter="url(#glow)"/>')
# out of the glass: the bands separate into the spectrum, fading with distance
w('  <g mask="url(#out)">')
w('    <g style="isolation:isolate">')
for blur in (True, False):
    for nm in WAVES:
        (q0, _, t0), (q1, _, t1) = rays[nm]
        e0, e1 = exit_far(q0, t0), exit_far(q1, t1)
        extra = ' opacity="0.7" filter="url(#glow)"' if blur else ""
        w(f'      <path d="M{pts(q0, e0, e1, q1)}Z" fill="{colour(nm)}"{extra} style="mix-blend-mode:screen"/>')
w("    </g>")
w("  </g>")
# edges of the solid: light along the lit ones, dark along the base
w(f'  <path d="M{pts(A2, A)}" stroke="#FFFFFF" stroke-width="2.4" stroke-linecap="round" fill="none"/>')
w(f'  <path d="M{pts(A, Bl)}" stroke="#FFFFFF" stroke-opacity="0.95" stroke-width="2.4" stroke-linecap="round" fill="none"/>')
w(f'  <path d="M{pts(A, Cr)}" stroke="#C9D4FF" stroke-opacity="0.7" stroke-width="2" stroke-linecap="round" fill="none"/>')
w(f'  <path d="M{pts(A2, B2, Bl)}" stroke="#FFFFFF" stroke-opacity="0.55" stroke-width="1.6" stroke-linejoin="round" fill="none"/>')
w(f'  <path d="M{pts(Bl, Cr)}" stroke="#0E0B3A" stroke-opacity="0.8" stroke-width="2" stroke-linecap="round" fill="none"/>')
w("</svg>")
OUT.write_text("\n".join(svg) + "\n", encoding="utf-8")
print(f"wrote {OUT}")
for nm in (400, 450, 500, 550, 600, 650, 700):
    print(f"  {nm} nm  n = {index(nm):.4f}  deviation {deviation(nm):6.2f} deg")
print(f"  incidence {INCIDENCE} deg, reflectance {R:.3f}")
