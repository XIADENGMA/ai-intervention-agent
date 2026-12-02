// Small hand-made Lottie files for the recorders. Each one uses a rule of the renderer that the
// real files may not reach: nested transforms, skew, fill rules, open paths, hidden items, opacity
// at every level, precompositions with a clip, a start time and a stretch, and the blend mode
// cache. They are built from the same pieces that After Effects writes, so lottie-web reads them
// as it reads a real file.

const prop = (k) => ({ a: 0, k });

/** A bezier path from `[x, y]` vertices. Tangents are relative to the vertex, as in the file. */
export function path(vertices, { closed = true, inTangents, outTangents, hd } = {}) {
  const zero = vertices.map(() => [0, 0]);
  const item = {
    ty: "sh",
    ix: 1,
    ks: { a: 0, k: { i: inTangents ?? zero, o: outTangents ?? zero, v: vertices, c: closed }, ix: 2 },
    nm: "path",
  };
  if (hd !== undefined) item.hd = hd;
  return item;
}

export function fill(rgb, { opacity = 100, rule = 1, hd } = {}) {
  const item = { ty: "fl", c: prop([...rgb, 1]), o: prop(opacity), r: rule, bm: 0, nm: "fill" };
  if (hd !== undefined) item.hd = hd;
  return item;
}

export function transform({ p = [0, 0], a = [0, 0], s = [100, 100], r = 0, o = 100, sk = 0, sa = 0 } = {}) {
  return { ty: "tr", p: prop(p), a: prop(a), s: prop(s), r: prop(r), o: prop(o), sk: prop(sk), sa: prop(sa), nm: "Transform" };
}

/** A group. The transform comes last, as the exporter writes it. */
export function group(items, tr = {}) {
  return { ty: "gr", it: [...items, transform(tr)], nm: "group", bm: 0 };
}

export function ks({ p = [0, 0, 0], a = [0, 0, 0], s = [100, 100, 100], r = 0, o = 100 } = {}) {
  return { o: prop(o), r: prop(r), p: prop(p), a: prop(a), s: prop(s) };
}

// `bm: null` leaves the key out, which is how a layer without a blend mode looks in a file.
export function shapeLayer(shapes, { ip = 0, op = 10, st = 0, sr, bm = 0, hd, transform: layerKs = ks(), ind = 1 } = {}) {
  const layer = { ddd: 0, ind, ty: 4, nm: `shape ${ind}`, sr: sr ?? 1, ks: layerKs, ao: 0, shapes, ip, op, st };
  if (bm !== null) layer.bm = bm;
  if (hd !== undefined) layer.hd = hd;
  return layer;
}

export function compLayer(refId, w, h, { ip = 0, op = 10, st = 0, sr, bm = 0, hd, transform: layerKs = ks(), ind = 1 } = {}) {
  const layer = { ddd: 0, ind, ty: 0, nm: `comp ${refId}`, refId, sr: sr ?? 1, ks: layerKs, ao: 0, w, h, ip, op, st };
  if (bm !== null) layer.bm = bm;
  if (hd !== undefined) layer.hd = hd;
  return layer;
}

export function animation({ fr = 12, ip = 0, op = 8, w = 100, h = 100, layers, assets = [] }) {
  return { v: "5.12.1", fr, ip, op, w, h, nm: "case", ddd: 0, assets, layers, markers: [] };
}

const square = (x, y, size) => [
  [x, y],
  [x + size, y],
  [x + size, y + size],
  [x, y + size],
];

const blob = {
  vertices: [
    [10, 40],
    [50, 5],
    [90, 45],
    [55, 95],
  ],
  inTangents: [
    [-12, 8],
    [-20, -6],
    [5, -18],
    [20, 10],
  ],
  outTangents: [
    [10, -14],
    [18, 7],
    [-4, 22],
    [-25, -9],
  ],
};

const red = [0.9, 0.1, 0.2];
const green = [0.1, 0.6, 0.3];
const blue = [0.2, 0.4, 0.8];
// 0.078431372549 * 255 is 19.99999999 in doubles and 20 only after the round to float32.
const edge = [0.078431372549, 0.5019607843137255, 1];

/** The cases, as `{ name, animation, frames }`. `frames` are the frames the recorder draws. */
export function cases() {
  const out = [];
  const add = (name, anim, frames) => out.push({ name, animation: anim, frames });
  const range = (from, to, step = 1) => {
    const list = [];
    for (let f = from; f <= to + 1e-9; f += step) list.push(Math.round(f * 1e6) / 1e6);
    return list;
  };

  add(
    "square",
    animation({
      op: 5,
      layers: [shapeLayer([group([path(square(10, 10, 80)), fill(red)])], { op: 4 })],
    }),
    range(0, 5),
  );

  add(
    "colours",
    animation({
      op: 3,
      layers: [
        shapeLayer(
          [
            group([path(square(0, 0, 30)), fill(edge)]),
            group([path(square(30, 0, 30)), fill([0, 1, 0.999999])]),
            group([path(square(60, 0, 30)), fill([1.0000001, -0.2, 0.5])]),
          ],
          { op: 3 },
        ),
      ],
    }),
    range(0, 2),
  );

  add(
    "bezier",
    animation({
      op: 2,
      layers: [
        shapeLayer(
          [group([path(blob.vertices, { inTangents: blob.inTangents, outTangents: blob.outTangents }), fill(blue)])],
          { op: 2 },
        ),
      ],
    }),
    range(0, 1),
  );

  add(
    "transforms",
    animation({
      op: 4,
      layers: [
        shapeLayer(
          [
            group(
              [
                path(blob.vertices, { inTangents: blob.inTangents, outTangents: blob.outTangents }),
                fill(blue, { opacity: 80 }),
              ],
              { p: [5, 7], a: [3, 4], s: [90, 110], r: -15, o: 60, sk: 10, sa: 20 },
            ),
          ],
          {
            op: 4,
            transform: ks({ p: [50, 60, 0], a: [10, 20, 0], s: [120, 80, 100], r: 30, o: 70 }),
          },
        ),
      ],
    }),
    range(0, 3),
  );

  add(
    "rotations",
    animation({
      op: 3,
      layers: range(0, 11).map((index) =>
        shapeLayer(
          [group([path(square(-10, -10, 20)), fill([index / 12, 0.5, 1 - index / 12])], { r: index * 33.7, p: [50, 50] })],
          { ind: index + 1, op: 3, transform: ks({ r: index * 91.3 - 400, a: [3, 3, 0], p: [10 + index * 7, 50, 0] }) },
        ),
      ),
    }),
    range(0, 2),
  );

  const inner = (rgb, tr) => group([path(square(0, 0, 20)), fill(rgb, { opacity: 90 })], tr);
  add(
    "nested",
    animation({
      op: 3,
      layers: [
        shapeLayer(
          [
            group(
              [
                group([path(square(0, 0, 40))], { p: [3, 4], r: 10 }),
                group([path(square(40, 40, 30)), fill(green, { opacity: 50 })], { s: [50, 150], o: 80 }),
                fill(red, { opacity: 75 }),
              ],
              { p: [10, 10], s: [110, 90], r: 5, o: 90 },
            ),
            inner(blue, { p: [60, 20], o: 50 }),
          ],
          { op: 3, transform: ks({ o: 80 }) },
        ),
      ],
    }),
    range(0, 2),
  );

  add(
    "paths",
    animation({
      op: 2,
      layers: [
        shapeLayer(
          [
            group([path(square(5, 5, 40), { closed: false }), fill(red, { rule: 1 })]),
            group([path([[70, 70]], { closed: true }), fill(green)]),
            group([path([], { closed: true }), fill(blue)]),
            group([path(square(50, 50, 40)), path(square(60, 60, 20)), fill(blue, { rule: 2 })]),
            group([path(square(0, 50, 30)), path(square(5, 55, 20)), fill(green, { rule: 1 })]),
          ],
          { op: 2 },
        ),
      ],
    }),
    range(0, 1),
  );

  add(
    "hidden and clear",
    animation({
      op: 4,
      layers: [
        shapeLayer([group([path(square(0, 0, 30), { hd: true }), fill(red)])], { ind: 1, op: 4 }),
        shapeLayer([group([path(square(30, 0, 30)), fill(green, { hd: true })])], { ind: 2, op: 4 }),
        shapeLayer([group([path(square(60, 0, 30)), fill(blue)])], { ind: 3, op: 4, hd: true }),
        shapeLayer([group([path(square(0, 40, 30)), fill(blue, { opacity: 0 })])], { ind: 4, op: 4 }),
        shapeLayer([group([path(square(30, 40, 30)), fill(red)])], { ind: 5, op: 4, transform: ks({ o: 0 }) }),
        shapeLayer([group([path(square(60, 40, 30)), fill(red)], { o: 0 })], { ind: 6, op: 4 }),
        shapeLayer([group([path(square(0, 70, 25)), fill(green)])], { ind: 7, op: 4, transform: ks({ o: -20 }) }),
      ],
    }),
    range(0, 3),
  );

  add(
    "merge paths",
    animation({
      op: 2,
      layers: [
        shapeLayer(
          [
            group([
              path(square(10, 10, 50)),
              path(square(30, 30, 50)),
              { ty: "mm", mm: 4, nm: "Merge Paths" },
              fill(red),
            ]),
          ],
          { op: 2 },
        ),
      ],
    }),
    range(0, 1),
  );

  add(
    "in and out",
    animation({
      op: 10,
      layers: [
        shapeLayer([group([path(square(0, 0, 20)), fill(red)])], { ind: 1, ip: 0, op: 3 }),
        shapeLayer([group([path(square(20, 0, 20)), fill(green)])], { ind: 2, ip: 2, op: 6 }),
        shapeLayer([group([path(square(40, 0, 20)), fill(blue)])], { ind: 3, ip: 5, op: 10 }),
        shapeLayer([group([path(square(60, 0, 20)), fill(red)])], { ind: 4, ip: 2.5, op: 7.5, st: -1.25 }),
        shapeLayer([group([path(square(80, 0, 20)), fill(green)])], { ind: 5, ip: 0, op: 10, st: 3 }),
      ],
    }),
    [...range(0, 10), 2.4, 2.5, 2.6, 4.75, 4.999, 7.5, 9.25, 0.5],
  );

  add(
    "in point not zero",
    animation({
      ip: 5,
      op: 13.5,
      layers: [
        shapeLayer([group([path(square(0, 0, 20)), fill(red)])], { ind: 1, ip: 5, op: 8 }),
        shapeLayer([group([path(square(20, 0, 20)), fill(green)])], { ind: 2, ip: 8, op: 13.5 }),
      ],
    }),
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 8.5, 0.5, 3.25],
  );

  const comp = (id, layers) => ({ id, layers, nm: id });
  add(
    "precompositions",
    animation({
      op: 12,
      assets: [
        comp("outer", [
          compLayer("deep", 40, 40, { ind: 1, ip: 0, op: 6, st: 1, transform: ks({ p: [10, 10, 0], o: 60 }) }),
          shapeLayer([group([path(square(0, 0, 60)), fill(green)])], { ind: 2, ip: 0, op: 8, bm: null }),
          shapeLayer([group([path(square(30, 30, 60)), fill(red)])], { ind: 3, ip: 3, op: 8, st: 1 }),
        ]),
        comp("deep", [
          shapeLayer([group([path(square(0, 0, 50)), fill(blue)])], { ind: 1, ip: 0, op: 3 }),
          shapeLayer([group([path(square(-10, -10, 30)), fill(red, { opacity: 50 })])], { ind: 2, ip: 2, op: 6 }),
        ]),
      ],
      layers: [
        compLayer("outer", 80, 60, {
          ind: 1,
          ip: 1,
          op: 12,
          st: 2,
          sr: 2,
          transform: ks({ p: [10, 10, 0], o: 50, s: [90, 90, 100], r: 10 }),
        }),
        shapeLayer([group([path(square(70, 70, 25)), fill(blue)])], { ind: 2, ip: 0, op: 12 }),
        compLayer("outer", 100, 100, { ind: 3, ip: 4, op: 9, bm: null, transform: ks({ o: 70 }) }),
      ],
    }),
    [...range(0, 12), 1.5, 6.25, 11.99],
  );

  add(
    "blend mode cache",
    animation({
      op: 3,
      assets: [comp("c", [shapeLayer([group([path(square(0, 0, 40)), fill(blue)])], { ind: 1, op: 3 })])],
      layers: [
        shapeLayer([group([path(square(0, 0, 20)), fill(red)])], { ind: 1, op: 3 }),
        shapeLayer([group([path(square(20, 0, 20)), fill(green)])], { ind: 2, op: 3, bm: null }),
        compLayer("c", 50, 50, { ind: 3, op: 3 }),
        shapeLayer([group([path(square(60, 0, 20)), fill(red)])], { ind: 4, op: 3 }),
        shapeLayer([group([path(square(80, 0, 20)), fill(red)])], { ind: 5, op: 3 }),
        compLayer("c", 50, 50, { ind: 6, op: 3, bm: null }),
        shapeLayer([group([path(square(0, 60, 20)), fill(green)])], { ind: 7, op: 3, bm: null }),
      ],
    }),
    range(0, 2),
  );

  add(
    "nested opacity",
    animation({
      op: 2,
      assets: [
        comp("half", [
          shapeLayer([group([path(square(0, 0, 60)), fill(blue)])], { ind: 1, op: 2, transform: ks({ o: 50 }) }),
          shapeLayer([group([path(square(10, 10, 30)), fill(red)])], { ind: 2, op: 2, transform: ks({ o: 50 }) }),
        ]),
      ],
      layers: [compLayer("half", 100, 100, { ind: 1, op: 2, transform: ks({ o: 50 }) })],
    }),
    range(0, 1),
  );

  add(
    "frame rate and length",
    animation({
      fr: 30,
      ip: 0,
      op: 7.8,
      layers: [
        shapeLayer([group([path(square(0, 0, 40)), fill(red)])], { ind: 1, ip: 0, op: 4 }),
        shapeLayer([group([path(square(50, 50, 40)), fill(blue)])], { ind: 2, ip: 4, op: 7.8 }),
      ],
    }),
    [0, 1, 2, 3, 3.9, 4, 5, 6, 7, 7.5],
  );

  // lottie-web writes `sr || 1`, so a stretch of zero is a stretch of one and not a division by zero.
  add(
    "stretch of zero",
    animation({
      op: 6,
      assets: [comp("c", [shapeLayer([group([path(square(0, 0, 40)), fill(blue)])], { ind: 1, ip: 2, op: 5 })])],
      layers: [compLayer("c", 60, 60, { ind: 1, op: 6, sr: 0, transform: ks({ p: [10, 10, 0] }) })],
    }),
    range(0, 5),
  );

  return out;
}
