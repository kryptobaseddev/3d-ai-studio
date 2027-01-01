# What a model script finds ready to use: shapes, and the usual ways to move, join and cut them. Millimeters, z up.
# The work is done by `_geo`, in shapes.rs. This text is run before the script, by the same runner (lib.rs).
import math as _math
import sys as _sys


class _NoComputer:
    """Python's own modules ask for `os`. There is none here, on purpose."""
    PathLike = str
    name, sep = "none", "/"

    def urandom(n):
        return bytes(n)


_sys.modules["os"] = _NoComputer

PI = _math.pi


def _nums(v):
    if isinstance(v, Array):
        return v.tolist()
    return [_nums(x) for x in v] if isinstance(v, (list, tuple)) else v


def _flatten(items):
    out = []
    for it in items:
        if isinstance(it, (list, tuple)):
            out.extend(_flatten(it))
        elif isinstance(it, Solid):
            out.append(it)
        else:
            raise TypeError(f"expected Solid, got {type(it).__name__}")
    return out


def _all(items):
    return [s._h for s in _flatten(items)]


def _shift(x, y, z):
    return [1, 0, 0, x, 0, 1, 0, y, 0, 0, 1, z]


class Solid:
    def __init__(self, h, name="solid", color=None, parts=None):
        self._h, self._name, self._color, self._parts, self._known = h, name, color, parts, None

    def _facts(self):
        if self._known is None:
            self._known = _geo("facts", self._h)
        return self._known

    def paint(self, color):
        return Solid(self._h, self._name, color, self._parts)

    @property
    def mesh(self):
        return _Mesh(self)

    @property
    def bounds(self):
        f = self._facts()
        return Array([list(f[0]), list(f[1])])

    @property
    def size(self):
        f = self._facts()
        return Array([b - a for a, b in zip(f[0], f[1])])

    @property
    def center(self):
        f = self._facts()
        return Array([(a + b) / 2 for a, b in zip(f[0], f[1])])

    @property
    def centroid(self):
        return Array(list(self._facts()[4]))

    @property
    def volume(self):
        return self._facts()[2]

    @property
    def is_manifold(self):
        return self._facts()[3]

    def __repr__(self):
        s = self.size
        return f"<Solid {self._name} size=({s[0]:.1f},{s[1]:.1f},{s[2]:.1f})mm>"

    def _xform(self, m):
        parts = [(_geo("move", h, m), c, n) for h, c, n in self._parts] if self._parts else None
        return Solid(_geo("move", self._h, m), self._name, self._color, parts)

    def translate(self, x=0, y=0, z=0):
        return self._xform(_shift(float(x), float(y), float(z)))

    def move(self, x=0, y=0, z=0):
        return self.translate(x, y, z)

    def at(self, x=0, y=0, z=0):
        c = self.center
        return self.translate(x - c[0], y - c[1], z - c[2])

    def rotate(self, angle_deg, axis, about=None):
        p = _nums(self.center if about is None else about)
        x, y, z = _nums(axis)
        n = _math.sqrt(x * x + y * y + z * z)
        if not n:
            raise ValueError("rotate needs a direction to turn around")
        x, y, z = x / n, y / n, z / n
        a = _math.radians(angle_deg)
        c, s = _math.cos(a), _math.sin(a)
        d = 1 - c
        r = [[c + x * x * d, x * y * d - z * s, x * z * d + y * s],
             [y * x * d + z * s, c + y * y * d, y * z * d - x * s],
             [z * x * d - y * s, z * y * d + x * s, c + z * z * d]]
        m = []
        for i in range(3):
            m.extend(r[i])
            m.append(p[i] - sum(r[i][j] * p[j] for j in range(3)))
        return self._xform(m)

    def rotate_x(self, angle_deg, about=None):
        return self.rotate(angle_deg, [1, 0, 0], about)

    def rotate_y(self, angle_deg, about=None):
        return self.rotate(angle_deg, [0, 1, 0], about)

    def rotate_z(self, angle_deg, about=None):
        return self.rotate(angle_deg, [0, 0, 1], about)

    def scale(self, factor, y=None, z=None):
        if y is not None or z is not None:
            factor = [factor, 1 if y is None else y, 1 if z is None else z]
        if isinstance(factor, (int, float)):
            c = self.center
            f, k = [float(factor)] * 3, 1 - float(factor)
            return self._xform([f[0], 0, 0, c[0] * k, 0, f[1], 0, c[1] * k, 0, 0, f[2], c[2] * k])
        f = _nums(factor)
        return self._xform([f[0], 0, 0, 0, 0, f[1], 0, 0, 0, 0, f[2], 0])

    def mirror(self, axis="x"):
        f = [1, 1, 1]
        f["xyz".index(axis)] = -1
        return self.scale(f)

    def on_bed(self):
        return self.translate(0, 0, -self._facts()[0][2])

    def center_xy(self):
        c = self.center
        return self.translate(-c[0], -c[1], 0)

    def union(self, *others):
        return union(self, *others)

    def difference(self, *others):
        return difference(self, *others)

    def intersection(self, *others):
        return intersection(self, *others)

    def hull(self, *others):
        return hull(self, *others)

    def __add__(self, other):
        return union(self, other)

    def __radd__(self, other):
        return self if other == 0 else union(other, self)        # so that sum(parts) works

    def __or__(self, other):
        return union(self, other)

    def __sub__(self, other):
        return difference(self, other)

    def __and__(self, other):
        return intersection(self, other)


class _Mesh:
    def __init__(self, solid):
        self._solid = solid
        self.bounds, self.extents, self.volume = solid.bounds, solid.size, solid.volume
        self.centroid, self.is_watertight, self.is_volume = solid.centroid, solid.is_manifold, solid.is_manifold

    @property
    def vertices(self):
        return Array(_geo("mesh", self._solid._h)[0])

    @property
    def faces(self):
        return Array(_geo("mesh", self._solid._h)[1])

    @property
    def area(self):
        return self._solid._facts()[5]


def _need(**sizes):
    for k, v in sizes.items():
        if not isinstance(v, (int, float)) or not v > 0:
            raise ValueError(f"{k} must be more than 0, not {v!r}")


def _rad(d, r, usual=5.0):
    v = float(d) / 2.0 if d is not None else float(r) if r is not None else usual
    _need(size=v)
    return v


def _put(h, name, center, tall, from_zero=False):
    """The kernel makes a shape with its middle at zero, or standing on zero."""
    z = (-tall / 2 if center else 0) if from_zero else (0 if center else tall / 2)
    return Solid(_geo("move", h, _shift(0, 0, z)) if z else h, name)


def deg(d):
    return _math.radians(d)


def box(x, y, z, center=True):
    _need(x=x, y=y, z=z)
    s = Solid(_geo("box", x, y, z), "box")
    return s if center else s.translate(x / 2, y / 2, z / 2)


def cube(s, center=True):
    return box(s, s, s, center)


def rounded_box(x, y, z, radius=2.0):
    _need(x=x, y=y, z=z)
    r = min(radius, x / 2 - 1e-3, y / 2 - 1e-3, z / 2 - 1e-3)
    if r <= 0:
        return box(x, y, z)
    ball, at = _geo("ball", r, 2), []
    for sx in (-1, 1):
        for sy in (-1, 1):
            for sz in (-1, 1):
                at.append(_geo("move", ball, _shift(sx * (x / 2 - r), sy * (y / 2 - r), sz * (z / 2 - r))))
    return Solid(_geo("hull", at), "rounded_box")


def cylinder(h, d=None, r=None, sections=64, center=True):
    _need(h=h)
    r = _rad(d, r)
    return _put(_geo("spin", [[0, -h / 2], [r, -h / 2], [r, h / 2], [0, h / 2]], 360, sections), "cylinder", center, h)


def cone(h, d=None, r=None, d_top=0.0, sections=64, center=True):
    _need(h=h)
    r0, r1 = _rad(d, r), float(d_top) / 2.0
    line = [[0, 0], [r0, 0], [0, h]] if r1 <= 1e-6 else [[0, 0], [r0, 0], [r1, h], [0, h]]
    return _put(_geo("spin", line, 360, sections), "cone", center, h, True)


def sphere(d=None, r=None, subdivisions=3):
    return Solid(_geo("ball", _rad(d, r), subdivisions), "sphere")


def ellipsoid(dx, dy, dz, subdivisions=3):
    _need(dx=dx, dy=dy, dz=dz)
    return Solid(_geo("move", _geo("ball", 0.5, subdivisions), [dx, 0, 0, 0, 0, dy, 0, 0, 0, 0, dz, 0]), "ellipsoid")


def capsule(h, d=None, r=None, sections=32):
    r, n = _rad(d, r), sections + sections % 2
    quarter = [_math.pi / 2 * i / (n // 2) for i in range(n // 2 + 1)]
    line = [[r * _math.sin(a), -r * _math.cos(a) - h / 2] for a in quarter] + [[r * _math.cos(a), r * _math.sin(a) + h / 2] for a in quarter]
    line[0][0] = line[-1][0] = 0
    return Solid(_geo("spin", line, 360, n), "capsule")


def torus(major_d, minor_d, sections=48):
    _need(major_d=major_d, minor_d=minor_d)
    n, big, small = max(16, sections // 2), major_d / 2, minor_d / 2
    ring = [2 * _math.pi * i / n for i in range(n)]
    return Solid(_geo("spin", [[big + small * _math.cos(a), small * _math.sin(a)] for a in ring + [0]], 360, sections), "torus")


def wedge(x, y, z):
    _need(x=x, y=y, z=z)
    return Solid(_geo("move", _geo("push", [[0, 0], [y, 0], [0, z]], x), [0, 0, 1, 0, 0, 1, 0, 0, -1, 0, 0, 0]), "wedge")


def prism(sides, d=None, r=None, h=10.0):
    r = _rad(d, r)
    ring = [2 * _math.pi * i / sides for i in range(sides)]
    return Polygon2D([[r * _math.cos(a), r * _math.sin(a)] for a in ring]).extrude(h)


class Polygon2D:
    def __init__(self, pts):
        self.pts = [[float(p[0]), float(p[1])] for p in _nums(pts)]

    def extrude(self, h, center=True):
        _need(h=h)
        return _put(_geo("push", self.pts, h), "extrude", center, h, True)

    def revolve(self, angle_deg=360.0, sections=64):
        return Solid(_geo("spin", self.pts, angle_deg, sections), "revolve")


def polygon(points):
    return Polygon2D(points)


def extrude(points, h, center=True):
    return Polygon2D(points).extrude(h, center)


def revolve(points, angle_deg=360.0, sections=64):
    return Polygon2D(points).revolve(angle_deg, sections)


def tube(h, d_outer, d_inner, sections=64, center=True):
    s = cylinder(h, d=d_outer, sections=sections) - cylinder(h * 1.05, d=d_inner, sections=sections)
    return _put(s._h, "tube", center, h)


def slot(length, width, height, center=True):
    span = max(length - width, 1e-3)
    end = cylinder(height, d=width, sections=48)
    s = union(end.translate(-span / 2), end.translate(span / 2), box(span, width, height))
    return _put(s._h, "slot", center, height)


def teardrop(d, h, sections=48, center=True):
    r = d / 2.0
    s = cylinder(h, r=r, sections=sections) + box(r * 1.414, r * 1.414, h).rotate_z(45).translate(0, r, 0)
    return _put(s._h, "teardrop", center, h)


def _ring(points):
    p = [[float(a[0]), float(a[1])] for a in _nums(points)]
    if len(p) > 1 and all(abs(a - b) <= 1e-8 + 1e-5 * abs(b) for a, b in zip(p[0], p[-1])):
        p.pop()
    return p


def twist_extrude(points, height, turns=1.0, layers=96, center=False):
    ring = _ring(points)
    if len(ring) < 3:
        raise ValueError("twist_extrude needs a polygon of >= 3 points")
    return _put(_geo("twist", ring, height, turns, layers), "twist_extrude", center, height, True)


def loft(sections, sections_closed=True):
    rings = [[[x, y, float(z)] for x, y in _ring(p)] for p, z in sections]
    if len({len(r) for r in rings}) != 1:
        raise ValueError("loft sections must all have the same point count")
    return Solid(_geo("skin", rings), "loft")


def text(string, size=10.0, height=2.0, font=None):
    _need(size=size, height=height)
    return Solid(_geo("text", str(string), size, height, font or ""), "text")


def load_mesh(path, repair=True):
    return Solid(_geo("load", str(path), bool(repair)), "imported")


def union(*solids):
    return Solid(_geo("join", _all(solids)), "union")


def difference(base, *cuts):
    return Solid(_geo("cut", _all([base, *cuts])), "difference")


def intersection(*solids):
    return Solid(_geo("share", _all(solids)), "intersection")


def hull(*solids):
    return Solid(_geo("hull", _all(solids)), "hull")


def paint(solid, color):
    return solid.paint(color)


def multicolor_union(*parts, default="#9aa7b2"):
    all_ = _flatten(parts)
    if not all_:
        raise ValueError("multicolor_union needs at least one part")
    kept = [(p._h, p._color or default, p._name or f"part{i + 1}") for i, p in enumerate(all_)]
    return Solid(_geo("join", [p[0] for p in kept]), "multicolor", kept[0][1], kept)


def linear_pattern(solid, count, dx=0, dy=0, dz=0):
    return [solid.translate(dx * i, dy * i, dz * i) for i in range(count)]


def circular_pattern(solid, count, radius=0, axis="z", start_deg=0):
    out = []
    for i in range(count):
        a = _math.radians(start_deg + 360.0 * i / count)
        u, v = radius * _math.cos(a), radius * _math.sin(a)
        if axis == "z":
            out.append(solid.translate(u, v, 0).rotate_z(_math.degrees(a), about=[0, 0, 0]))
        else:
            out.append(solid.translate(u, 0, v) if axis == "y" else solid.translate(0, u, v))
    return out


def interference(a, b):
    return _geo("overlap", a._h, b._h)


def arrange_on_bed(solids, gap=5.0):
    out, x = [], 0.0
    for s in _flatten([solids]):
        lo, hi = s._facts()[0], s._facts()[1]
        out.append(s.translate(x - lo[0], 0, -lo[2]))
        x += hi[0] - lo[0] + gap
    return out


# ---- the part of numpy that model scripts use

def _depth(a):
    return 1 + _depth(a[0] if a else 0) if isinstance(a, list) else 0


def _mix(f, a, b):
    da, db = _depth(a), _depth(b)
    if not da and not db:
        return f(a, b)
    if da > db:
        return [_mix(f, x, b) for x in a]
    if db > da:
        return [_mix(f, a, x) for x in b]
    if len(a) == len(b):
        return [_mix(f, x, y) for x, y in zip(a, b)]
    if len(a) == 1:
        return [_mix(f, a[0], y) for y in b]
    if len(b) == 1:
        return [_mix(f, x, b[0]) for x in a]
    raise ValueError(f"operands could not be broadcast together with lengths {len(a)} {len(b)}")


def _each(f, a):
    return [_each(f, x) for x in a] if isinstance(a, list) else f(a)


def _wrap(a):
    return Array(a) if isinstance(a, list) else a


def _flat(a):
    return [y for x in a for y in _flat(x)] if isinstance(a, list) else [a]


def _turned(a):
    return [list(r) for r in zip(*a)] if _depth(a) > 1 else a


class Array:
    def __init__(self, a):
        self.a = a

    def tolist(self):
        return _each(lambda x: x, self.a)

    def copy(self):
        return Array(self.tolist())

    def astype(self, kind):
        return Array(_each(int if "int" in str(kind) else bool if "bool" in str(kind) else float, self.a))

    @property
    def shape(self):
        s, a = [], self.a
        while isinstance(a, list):
            s.append(len(a))
            a = a[0] if a else 0
        return tuple(s)

    @property
    def ndim(self):
        return _depth(self.a)

    @property
    def size(self):
        return len(_flat(self.a))

    @property
    def T(self):
        return Array(_turned(self.a))

    def ravel(self):
        return Array(_flat(self.a))

    def flatten(self):
        return self.ravel()

    def reshape(self, *shape):
        shape = list(shape[0]) if isinstance(shape[0], (tuple, list)) else list(shape)
        out = _flat(self.a)
        if -1 in shape:
            rest = 1
            for n in shape:
                rest *= n if n != -1 else 1
            shape[shape.index(-1)] = len(out) // rest
        for n in shape[:0:-1]:
            out = [out[i:i + n] for i in range(0, len(out), n)]
        return Array(out)

    def _over(self, f, axis):
        if axis is None:
            return f(_flat(self.a))
        rows = self.a if axis in (1, -1) and self.ndim > 1 else _turned(self.a)
        return Array([f(r) for r in rows]) if self.ndim > 1 else f(self.a)

    def sum(self, axis=None):
        return self._over(sum, axis)

    def min(self, axis=None):
        return self._over(min, axis)

    def max(self, axis=None):
        return self._over(max, axis)

    def mean(self, axis=None):
        return self._over(lambda v: sum(v) / len(v), axis)

    def any(self, axis=None):
        return self._over(any, axis)

    def all(self, axis=None):
        return self._over(all, axis)

    def argmax(self):
        v = _flat(self.a)
        return v.index(max(v))

    def argmin(self):
        v = _flat(self.a)
        return v.index(min(v))

    def round(self, n=0):
        return Array(_each(lambda x: round(x, n), self.a))

    def dot(self, other):
        return np.dot(self, other)

    def __len__(self):
        return len(self.a)

    def __iter__(self):
        return iter([_wrap(x) for x in self.a])

    def __contains__(self, x):
        return x in _flat(self.a)

    def __getitem__(self, i):
        if isinstance(i, tuple):
            first = self[i[0]]
            rest = i[1:] if len(i) > 2 else i[1]
            if isinstance(first, Array) and isinstance(i[0], (slice, list, Array)):
                return Array([_nums(Array(r)[rest]) for r in first.a])
            return first[rest]
        if isinstance(i, (list, Array)):
            i = _nums(i)
            if i and isinstance(i[0], bool):
                return Array([x for x, yes in zip(self.a, i) if yes])
            return Array([self.a[k] for k in i])
        return _wrap(self.a[i])

    def __setitem__(self, i, v):
        v = _nums(v)
        if isinstance(i, tuple):
            rest = i[1:] if len(i) > 2 else i[1]
            if isinstance(i[0], (slice, list, Array)):
                rows = self[i[0]].a
                for k, r in enumerate(rows):
                    Array(r)[rest] = v[k] if isinstance(v, list) and len(v) == len(rows) else v
            else:
                Array(self.a[i[0]])[rest] = v
        elif isinstance(i, slice):
            n = len(self.a[i])
            at = list(range(len(self.a)))[i]
            for k in range(n):
                self.a[at[k]] = v[k] if isinstance(v, list) and len(v) == n else v
        elif isinstance(i, (list, Array)):
            i = _nums(i)
            at = [k for k, yes in enumerate(i) if yes] if i and isinstance(i[0], bool) else i
            for n, k in enumerate(at):
                self.a[k] = v[n] if isinstance(v, list) and len(v) == len(at) else v
        else:
            self.a[i] = v

    def _do(self, f, other):
        return Array(_mix(f, self.a, _nums(other)))

    def __add__(self, o):
        return self._do(lambda a, b: a + b, o)

    def __radd__(self, o):
        return self._do(lambda a, b: b + a, o)

    def __sub__(self, o):
        return self._do(lambda a, b: a - b, o)

    def __rsub__(self, o):
        return self._do(lambda a, b: b - a, o)

    def __mul__(self, o):
        return self._do(lambda a, b: a * b, o)

    def __rmul__(self, o):
        return self._do(lambda a, b: a * b, o)

    def __truediv__(self, o):
        return self._do(lambda a, b: a / b, o)

    def __rtruediv__(self, o):
        return self._do(lambda a, b: b / a, o)

    def __floordiv__(self, o):
        return self._do(lambda a, b: a // b, o)

    def __mod__(self, o):
        return self._do(lambda a, b: a % b, o)

    def __pow__(self, o):
        return self._do(lambda a, b: a ** b, o)

    def __rpow__(self, o):
        return self._do(lambda a, b: b ** a, o)

    def __matmul__(self, o):
        return np.dot(self, o)

    def __neg__(self):
        return Array(_each(lambda x: -x, self.a))

    def __abs__(self):
        return Array(_each(abs, self.a))

    def __lt__(self, o):
        return self._do(lambda a, b: a < b, o)

    def __le__(self, o):
        return self._do(lambda a, b: a <= b, o)

    def __gt__(self, o):
        return self._do(lambda a, b: a > b, o)

    def __ge__(self, o):
        return self._do(lambda a, b: a >= b, o)

    def __eq__(self, o):
        return self._do(lambda a, b: a == b, o)

    def __ne__(self, o):
        return self._do(lambda a, b: a != b, o)

    def __and__(self, o):
        return self._do(lambda a, b: a and b, o)

    def __or__(self, o):
        return self._do(lambda a, b: a or b, o)

    def __invert__(self):
        return Array(_each(lambda x: not x, self.a))

    def __repr__(self):
        return f"array({self.a})"


def _one(f):
    """For a number or for each number of a list."""
    return lambda x, *more: _wrap(_each(lambda v: f(v, *more), _nums(x)))


def _two(f):
    def both(a, b):
        return _wrap(_mix(f, _nums(a), _nums(b)))
    return both


def _filled(n, v):
    n = list(n) if isinstance(n, (tuple, list)) else [n]
    return [_filled(n[1:], v) if n[1:] else v for _ in range(n[0])]


class _Lin:
    def norm(self, a, axis=None):
        a = _nums(a)
        if axis is None:
            return _math.sqrt(sum(x * x for x in _flat(a)))
        return Array([_math.sqrt(sum(x * x for x in r)) for r in (a if axis in (1, -1) else _turned(a))])


class _Chance:
    def __init__(self, seed=None):
        import random
        self._r = random.Random(seed)

    def default_rng(self, seed=None):
        return _Chance(seed)

    def RandomState(self, seed=None):
        return _Chance(seed)

    def seed(self, seed=None):
        self._r.seed(seed)

    def _of(self, f, size):
        return f() if size is None else Array(_each(lambda _: f(), _filled(size, 0)))

    def uniform(self, low=0.0, high=1.0, size=None):
        return self._of(lambda: self._r.uniform(low, high), size)

    def random(self, size=None):
        return self._of(self._r.random, size)

    def rand(self, *size):
        return self._of(self._r.random, size or None)

    def normal(self, loc=0.0, scale=1.0, size=None):
        return self._of(lambda: self._r.gauss(loc, scale), size)

    def randint(self, low, high=None, size=None):
        low, high = (0, low) if high is None else (low, high)
        return self._of(lambda: self._r.randrange(low, high), size)

    def integers(self, low, high=None, size=None):
        return self.randint(low, high, size)

    def choice(self, a, size=None):
        return self._of(lambda: self._r.choice(_nums(a)), size)


class _Numpy:
    pi = _math.pi
    e = _math.e
    inf = _math.inf
    nan = _math.nan
    newaxis = None
    float64 = "float64"
    float32 = "float32"
    int64 = "int64"
    int32 = "int32"
    uint8 = "uint8"
    bool_ = "bool"
    ndarray = Array

    def __init__(self):
        one = {"sin": _math.sin, "cos": _math.cos, "tan": _math.tan, "arcsin": _math.asin, "arccos": _math.acos, "arctan": _math.atan, "sinh": _math.sinh, "cosh": _math.cosh,
               "tanh": _math.tanh, "sqrt": _math.sqrt, "exp": _math.exp, "log": _math.log, "log2": _math.log2, "log10": _math.log10, "abs": abs, "absolute": abs, "fabs": abs, "radians": _math.radians,
               "deg2rad": _math.radians, "degrees": _math.degrees, "rad2deg": _math.degrees, "floor": lambda x: float(_math.floor(x)), "ceil": lambda x: float(_math.ceil(x)),
               "round": lambda x, n=0: round(x, n), "around": lambda x, n=0: round(x, n), "rint": lambda x: float(round(x)), "sign": lambda x: (x > 0) - (x < 0), "square": lambda x: x * x,
               "isfinite": _math.isfinite, "isnan": _math.isnan, "logical_not": lambda x: not x, "sinc": lambda x: _math.sin(_math.pi * x) / (_math.pi * x) if x else 1.0}
        two = {"arctan2": _math.atan2, "hypot": _math.hypot, "maximum": max, "minimum": min, "power": lambda a, b: a ** b, "mod": lambda a, b: a % b, "add": lambda a, b: a + b,
               "subtract": lambda a, b: a - b, "multiply": lambda a, b: a * b, "divide": lambda a, b: a / b, "logical_and": lambda a, b: bool(a and b), "logical_or": lambda a, b: bool(a or b)}
        for k, f in one.items():
            setattr(self, k, _one(f))
        for k, f in two.items():
            setattr(self, k, _two(f))
        self.linalg, self.random = _Lin(), _Chance(0)

    def array(self, a, dtype=None, copy=True):
        a = _nums(list(a) if isinstance(a, (range, map, zip, filter)) else a)
        if not isinstance(a, list):
            return a
        out = Array(_each(lambda x: x, a))
        if dtype is not None:
            return out.astype(dtype)
        return out.astype(float) if any(isinstance(x, float) for x in _flat(a)) else out

    def asarray(self, a, dtype=None):
        return self.array(a, dtype)

    def isscalar(self, a):
        return isinstance(a, (int, float, str))

    def linspace(self, a, b, num=50, endpoint=True):
        n = num - 1 if endpoint else num
        return Array([a + (b - a) * i / n if n else float(a) for i in range(num)])

    def arange(self, a, b=None, step=1):
        a, b = (0, a) if b is None else (a, b)
        return Array([a + step * i for i in range(max(0, _math.ceil((b - a) / step)))])

    def zeros(self, n, dtype=None):
        return Array(_filled(n, 0.0))

    def ones(self, n, dtype=None):
        return Array(_filled(n, 1.0))

    def full(self, n, v, dtype=None):
        return Array(_filled(n, v))

    def zeros_like(self, a):
        return Array(_each(lambda x: 0.0, _nums(a)))

    def ones_like(self, a):
        return Array(_each(lambda x: 1.0, _nums(a)))

    def full_like(self, a, v):
        return Array(_each(lambda x: v, _nums(a)))

    def eye(self, n):
        return Array([[float(i == j) for j in range(n)] for i in range(n)])

    def column_stack(self, all_):
        cols = []
        for c in all_:
            c = _nums(c)
            cols.extend(_turned(c) if _depth(c) > 1 else [c])
        return Array(_turned(cols))

    def vstack(self, all_):
        return Array([r for a in all_ for r in (_nums(a) if _depth(_nums(a)) > 1 else [_nums(a)])])

    def hstack(self, all_):
        return self.concatenate(all_, 1 if _depth(_nums(all_[0])) > 1 else 0)

    def concatenate(self, all_, axis=0):
        all_ = [_nums(a) for a in all_]
        if axis in (1, -1) and _depth(all_[0]) > 1:
            return Array([[x for r in rows for x in r] for rows in zip(*all_)])
        return Array([x for a in all_ for x in a])

    def stack(self, all_, axis=0):
        all_ = [_nums(a) for a in all_]
        return Array(all_ if axis == 0 else _turned(all_))

    def append(self, a, b, axis=None):
        b = _nums(b)
        a = _nums(a)
        if axis is None:
            return Array(_flat(a) + _flat(b))
        return self.concatenate([a, b], axis)

    def cross(self, a, b):
        a, b = _nums(a), _nums(b)
        if len(a) == 2:
            return a[0] * b[1] - a[1] * b[0]
        return Array([a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]])

    def dot(self, a, b):
        a, b = _nums(a), _nums(b)
        if _depth(a) == 1:
            return sum(x * y for x, y in zip(a, b)) if _depth(b) == 1 else self.dot(_turned(b), a)
        return Array([_nums(self.dot(r, b)) for r in a])

    def where(self, yes, a=None, b=None):
        yes = _nums(yes)
        if a is None:
            return (Array([i for i, y in enumerate(yes) if y]),)
        a, b = _nums(a), _nums(b)
        at = lambda v, i: v[i] if isinstance(v, list) else v
        return Array([at(a, i) if y else at(b, i) for i, y in enumerate(yes)])

    def clip(self, x, lo, hi):
        return _wrap(_each(lambda v: min(max(v, lo), hi), _nums(x)))

    def interp(self, x, xs, ys):
        xs, ys = _nums(xs), _nums(ys)

        def at(v):
            if v <= xs[0]:
                return float(ys[0])
            for i in range(1, len(xs)):
                if v <= xs[i]:
                    return ys[i - 1] + (ys[i] - ys[i - 1]) * (v - xs[i - 1]) / ((xs[i] - xs[i - 1]) or 1)
            return float(ys[-1])
        return _wrap(_each(at, _nums(x)))

    def cumsum(self, a):
        out, n = [], 0
        for x in _flat(_nums(a)):
            n += x
            out.append(n)
        return Array(out)

    def diff(self, a):
        a = _nums(a)
        return Array([_mix(lambda x, y: y - x, p, q) for p, q in zip(a, a[1:])])

    def roll(self, a, n, axis=0):
        a = _nums(a)
        n = n % len(a) if a else 0
        return Array(a[-n:] + a[:-n] if n else a)

    def tile(self, a, n):
        return Array(_nums(a) * n)

    def repeat(self, a, n):
        return Array([x for x in _flat(_nums(a)) for _ in range(n)])

    def flip(self, a):
        return Array(_nums(a)[::-1])

    def outer(self, a, b):
        return Array([[x * y for y in _nums(b)] for x in _nums(a)])

    def meshgrid(self, a, b):
        a, b = _nums(a), _nums(b)
        return Array([list(a) for _ in b]), Array([[y] * len(a) for y in b])

    def allclose(self, a, b, atol=1e-8):
        return all(_flat(_mix(lambda x, y: abs(x - y) <= atol + 1e-5 * abs(y), _nums(a), _nums(b))))

    def isclose(self, a, b, atol=1e-8):
        return _wrap(_mix(lambda x, y: abs(x - y) <= atol + 1e-5 * abs(y), _nums(a), _nums(b)))

    def _of(self, a):
        a = _nums(a)
        return Array(a if isinstance(a, list) else [a])

    def sum(self, a, axis=None):
        return self._of(a).sum(axis)

    def min(self, a, axis=None):
        return self._of(a).min(axis)

    def max(self, a, axis=None):
        return self._of(a).max(axis)

    def amin(self, a, axis=None):
        return self.min(a, axis)

    def amax(self, a, axis=None):
        return self.max(a, axis)

    def mean(self, a, axis=None):
        return self._of(a).mean(axis)

    def any(self, a, axis=None):
        return self._of(a).any(axis)

    def all(self, a, axis=None):
        return self._of(a).all(axis)

    def sort(self, a):
        return Array(sorted(_nums(a)))

    def unique(self, a):
        return Array(sorted(set(_flat(_nums(a)))))

    def argmin(self, a):
        return self._of(a).argmin()

    def argmax(self, a):
        return self._of(a).argmax()

    def transpose(self, a):
        return Array(_turned(_nums(a)))


np = _Numpy()


class _Words:
    pass


dsl = _Words()
dsl.__all__ = ["PI", "deg", "Solid", "Polygon2D", "box", "cube", "rounded_box", "cylinder", "cone", "sphere", "ellipsoid", "capsule", "torus", "prism", "tube", "slot",
               "teardrop", "wedge", "polygon", "extrude", "revolve", "twist_extrude", "loft", "text", "load_mesh", "hull", "union", "difference", "intersection", "paint",
               "multicolor_union", "linear_pattern", "circular_pattern", "interference", "arrange_on_bed"]
for _k in dsl.__all__:
    setattr(dsl, _k, globals()[_k])
np.__all__ = [k for k in dir(np) if not k.startswith("_")]


# ---- running a script

_SAFE = ["abs", "all", "any", "bool", "dict", "divmod", "enumerate", "filter", "float", "frozenset", "int", "len", "list", "map", "max", "min", "next", "iter", "object",
         "pow", "range", "reversed", "round", "set", "slice", "sorted", "str", "sum", "tuple", "zip", "isinstance", "hasattr", "getattr", "setattr", "type", "repr", "property",
         "staticmethod", "classmethod", "super", "callable", "chr", "ord", "__build_class__", "ValueError", "TypeError", "RuntimeError", "ZeroDivisionError", "IndexError",
         "KeyError", "AttributeError", "ArithmeticError", "OverflowError", "StopIteration", "NotImplementedError", "AssertionError", "Exception"]
_NAME = "<authored-model>"


def _import(name, globals=None, locals=None, fromlist=(), level=0):
    if name in ("math", "random", "itertools", "functools", "statistics", "collections", "typing"):
        return __import__(name)
    first, _, rest = name.partition(".")
    whole = _Words()
    whole.dsl = dsl
    base = {"numpy": np, "studio3d": whole}.get(first)
    if base is None or rest and not hasattr(base, rest) or base is whole and not rest and any(n != "dsl" for n in fromlist or ()):
        raise ImportError(f"{name!r} is not available to model scripts")
    return getattr(base, rest) if rest and fromlist else base


def _where(e):
    """The last line of the script itself that was at work."""
    line = e.lineno if isinstance(e, SyntaxError) else None
    at = e.__traceback__
    while at is not None and not isinstance(e, SyntaxError):
        if at.tb_frame.f_code.co_filename == _NAME:
            line = at.tb_lineno
        at = at.tb_next
    return line


def _run(code, params):
    import builtins
    safe = {n: getattr(builtins, n) for n in _SAFE}
    safe["__import__"] = _import
    safe["print"] = lambda *a, **k: None
    g = {"__builtins__": safe, "__name__": "__studio3d_model__", "dsl": dsl, "P": params}
    for k in dsl.__all__:
        g[k] = getattr(dsl, k)
    try:
        exec(compile(code, _NAME, "exec"), g)
        made = g.get("result")
        if made is None:
            if not callable(g.get("build")):
                raise RuntimeError("authored script produced no model: define `build()` returning a Solid, or assign a module-level `result`.")
            made = g["build"]()
        if not isinstance(made, Solid):
            raise TypeError(f"model must be a Solid, got {type(made).__name__}")
    except BaseException as e:
        line, said = _where(e), f"{type(e).__name__}: {e.msg if isinstance(e, SyntaxError) else e}"
        lines = code.split("\n")
        if line and line <= len(lines):
            said = f"line {line}: {lines[line - 1].strip()}\n{said}"
        return said
    return [made._h, [list(p) for p in made._parts or []]]
