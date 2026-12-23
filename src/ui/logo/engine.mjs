/* Kryo.to logo engine. Everything is drawn on one pixel grid: cells are 0 empty, 1 ink, 2 key side, 3 standby red. */
export const KRYO = (function () {
  var GL = {
    K: ['XX..XX', 'XX.XX.', 'XXXX..', 'XXXX..', 'XX.XX.', 'XX..XX'],
    k: ['XX....', 'XX....', 'XX..XX', 'XX.XX.', 'XXXX..', 'XXXX..', 'XX.XX.', 'XX..XX'],
    r: ['XX.XX', 'XXXXX', 'XXX..', 'XX...', 'XX...', 'XX...'],
    y: ['XX..XX', 'XX..XX', 'XX..XX', 'XX..XX', 'XXXXXX', '.XXXXX', '....XX', 'XXXXXX', 'XXXXX.'],
    o: ['.XXXX.', 'XXXXXX', 'XX..XX', 'XX..XX', 'XXXXXX', '.XXXX.'],
    d: ['....XX', '....XX', '.XXXXX', 'XXXXXX', 'XX..XX', 'XX..XX', 'XXXXXX', '.XXXXX'],
    p: ['..XX..', '..XX..', 'XXXXXX', 'XXXXXX', '..XX..', '..XX..'],
    t: ['..XX..', '..XX..', 'XXXXXX', 'XXXXXX', '..XX..', '..XX..', '..XX..'],
    dot: ['XX', 'XX']
  };
  var DESC = { y: 3 };
  var FRAMES = 336, FPS = 30, HOLD_END = 324;

  function buf(W, H) { return { W: W, H: H, b: new Uint8Array(W * H) }; }
  function dith(x, y, lv) {
    if (lv >= 1) return true;
    if (lv >= 0.7) return !((x & 1) === 0 && (y & 1) === 0);
    if (lv >= 0.45) return ((x + y) & 1) === 0;
    if (lv > 0) return (x & 1) === 0 && (y & 1) === 0;
    return false;
  }
  function set(B, x, y, v, lv) {
    if (x < 0 || y < 0 || x >= B.W || y >= B.H) return;
    if (lv !== undefined && !dith(x, y, lv)) return;
    B.b[y * B.W + x] = v;
  }
  function rect(B, x, y, w, h, v, lv) {
    x = Math.round(x); y = Math.round(y); w = Math.round(w); h = Math.round(h);
    for (var j = 0; j < h; j++) for (var i = 0; i < w; i++) set(B, x + i, y + j, v, lv);
  }
  /* A letter standing on its baseline. sy stretches it up from the baseline (and the tail down). */
  function letter(B, n, x, base, s, v, sy, lv) {
    var g = GL[n], ds = DESC[n] || 0, up = g.length - ds, w = g[0].length;
    if (sy === undefined) sy = 1;
    x = Math.round(x); base = Math.round(base);
    var hu = Math.round(up * s * sy), hd = Math.round(ds * s * sy), i, j, r, c;
    for (j = 0; j < hu; j++) { r = Math.min(up - 1, Math.floor(j * up / hu)); for (i = 0; i < w * s; i++) { c = Math.floor(i / s); if (g[r][c] === 'X') set(B, x + i, base - hu + j, v, lv); } }
    for (j = 0; j < hd; j++) { r = up + Math.min(ds - 1, Math.floor(j * ds / hd)); for (i = 0; i < w * s; i++) { c = Math.floor(i / s); if (g[r][c] === 'X') set(B, x + i, base + j, v, lv); } }
  }
  /* A key: raise > 0 lifts the face and shows its side, raise < 0 sinks it. */
  function key(B, n, x, base, s, raise, lv) {
    for (var q = 0; q < raise; q++) letter(B, n, x, base - q, s, 2, 1, lv);
    letter(B, n, x, base - raise, s, 1, 1, lv);
  }
  /* The D-pad. dir is 'u','d','l','r' or '', a is how far it tilts, foot turns the plus into a t. */
  function dpad(B, x, base, s, foot, dir, a, raise) {
    raise = raise || 0;
    if (!dir || !a) { key(B, foot ? 't' : 'p', x, base, s, raise); return; }
    var h = (foot ? 7 : 6) * s, top = Math.round(base) - h, u = 2 * s; x = Math.round(x);
    var P = { u: [u, 0, u, u], l: [0, u, u, u], r: [2 * u, u, u, u], d: [u, 2 * u, u, foot ? u + s : u] };
    var opp = { u: 'd', d: 'u', l: 'r', r: 'l' }[dir], m;
    rect(B, x + u, top + u, u, u, 1);
    for (m in P) {
      var q = P[m];
      if (m === opp) { rect(B, x + q[0], top + q[1], q[2], q[3], 2); rect(B, x + q[0], top + q[1] - a, q[2], q[3], 1); }
      else if (m === dir) { rect(B, x + q[0], top + q[1] + (dir === 'd' ? 0 : a), q[2], q[3] - (dir === 'u' ? a : 0), 2); }
      else rect(B, x + q[0], top + q[1], q[2], q[3], 1);
    }
  }
  function ring(B, cx, cy, r, th, v, lv) {
    for (var y = Math.floor(cy - r - th); y <= cy + r + th; y++) for (var x = Math.floor(cx - r - th); x <= cx + r + th; x++) {
      var dx = x + 0.5 - cx, dy = y + 0.5 - cy, d = Math.sqrt(dx * dx + dy * dy);
      if (d >= r && d < r + th && x >= 0 && y >= 0 && x < B.W && y < B.H && B.b[y * B.W + x] === 0) set(B, x, y, v, lv);
    }
  }
  function box(B, cx, cy, w, h, v, lv) { rect(B, Math.round(cx - w / 2), Math.round(cy - h / 2), w, h, v, lv); }

  function tab(f, at, arr) { var i = f - at; return i < 0 ? arr[0] : i >= arr.length ? arr[arr.length - 1] : arr[i]; }
  function on(f, a, b) { return f >= a && f < b; }
  function mix(a, b, p) { return a + (b - a) * p; }
  /* Settling curve with one small overshoot, sampled in steps. */
  function snap(f, at, n) {
    var p = (f - at) / n; if (p <= 0) return 0; if (p >= 1) return 1;
    var q = p - 1, c = 1.4; return 1 + (c + 1) * q * q * q + c * q * q;
  }
  function grow(f, at) { return tab(f, at - 1, [0, 0.4, 1.35, 1.15, 0.9, 1]); }
  function fold(f, at) { return tab(f, at - 1, [1, 1.12, 0.6, 0.2, 0]); }
  function hop(f, at) { return tab(f, at - 1, [0, -2, -3, -2, 0, 0]); }

  /* Word layouts in letter units: left edge of every letter, and the total width. */
  var L = {
    full: { k: 0, r: 7, y: 13, o: 20, dot: 28, t: 31, O: 38, W: 44 },
    shut: { k: 0, r: 7, y: 13, o: 20, dot: 26, t: 27, O: 34, W: 40 },
    word: { k: 0, r: 7, y: 13, o: 20, d: 31, dot: 40, q: 38, T: 45, t: 56, O: 63, W: 69 },
    gap: { k: 0, r: 7, y: 13, o: 20, dot: 28, t: 31, O: 38, W: 44 },
    late: { k: 0, r: 7, y: 13, o: 20, dot: 32, t: 35, O: 42, W: 48 },
    c0: { k: 0, dot: 8, t: 11, O: 18, W: 24 },
    c1: { k: 0, r: 7, dot: 14, t: 17, O: 24, W: 30 },
    c2: { k: 0, r: 7, y: 13, dot: 21, t: 24, O: 31, W: 37 }
  };

  function render(f, o) {
    o = o || {};
    var W = o.W || 160, H = o.H || 90, S = o.S || 4, s = o.s || 2, B = buf(W, H);
    var cx = W / 2, cy = Math.floor(H / 2), base = cy + 5 * s / 2 | 0, P = 4 * S, G6 = 6 * S, D = 2 * S, d = 2 * s;
    base = cy - Math.floor(11 * s / 2) + 8 * s;
    f = ((f % FRAMES) + FRAMES) % FRAMES;
    function X(st, n) { return Math.round((W - L[st].W * s) / 2) + L[st][n] * s; }

    /* ---------- standby, the button, the icon ---------- */
    if (f < 99) {
      var ox = 0, oy = 0, kx = cx - P, px = cx - P, py = 0, i;
      /* sideways: the D-pad arrives on frame 48 and shoves the button over */
      var pIn = tab(f, 44, [-3, -2.2, -1.2, -0.45, 0, 0.35, 0.95, 1.08, 1.04, 1]);
      var contact = cx - G6;
      px = pIn <= 0 ? contact + pIn * (cx + G6 / 2) / 2.2 : mix(contact, cx - P, pIn);
      ox = f < 48 ? cx : mix(cx, cx + P, tab(f, 48, [0.12, 0.7, 1.08, 1.12, 1.06, 1]));
      var dx = f < 49 ? cx : mix(cx, cx + P, tab(f, 49, [0.12, 0.7, 1.08, 1.12, 1.06, 1]));
      /* downwards: the K lands on frame 60 and shoves the row down */
      var kIn = tab(f, 56, [-3, -2.2, -1.2, -0.45, 0, 0.6, 1, 1.12, 1.06, 1]);
      var ky = kIn <= 0 ? cy - G6 + kIn * (cy) / 2.2 : mix(cy - G6, cy - P, kIn);
      var row = f < 60 ? cy : mix(cy, cy + P, tab(f, 60, [0.12, 0.7, 1, 1.12, 1.06, 1]));
      var pop = Math.min(2 * P, cy - D - 1); /* how high the dot jumps, kept inside the frame */
      var dRow = f < 60 ? cy - pop : mix(cy - pop, cy - P, tab(f, 60, [0.05, 0.5, 0.9, 1.12, 1.06, 1]));
      /* the four-way test: each press nudges the whole icon */
      var dir = '', tilt = 0, nx = 0, ny = 0, seq = ['u', 'd', 'l', 'r'];
      if (on(f, 72, 96)) {
        i = Math.floor((f - 72) / 6); var q = (f - 72) % 6;
        dir = q < 4 ? seq[i] : ''; tilt = Math.max(1, S / 2 | 0);
        var n = [1, 2, 2, 1, 0, 0][q] * Math.max(1, S / 2) / 2 * 1.5;
        nx = dir === 'l' ? -n : dir === 'r' ? n : 0; ny = dir === 'u' ? -n : dir === 'd' ? n : 0;
        nx = Math.round(nx); ny = Math.round(ny);
      }
      var press = on(f, 96, 99);
      /* power-on pulse */
      if (on(f, 25, 33)) ring(B, cx, cy, tab(f, 25, [14, 20, 26, 32, 38, 44, 50, 56]) * S / 4, 2, 2, tab(f, 25, [1, 1, 0.7, 0.7, 0.45, 0.45, 0.2, 0.2]));
      /* the button */
      if (f >= 24) {
        var lift = f < 34 ? tab(f, 24, [0, 0, 2, 2, 2, 1, 0]) : f < 48 ? tab(f, 34, [-1, -1, 3, 2, 1, 0]) : press ? -2 : 0;
        key(B, 'o', ox - G6 / 2 + nx, row + G6 / 2 + ny, S, lift, tab(f, 24, [0.2, 0.5, 1]));
      }
      if (f >= 45) dpad(B, px - G6 / 2 + nx, row + G6 / 2 + ny, S, false, dir, tilt, 0);
      if (f >= 57) letter(B, 'K', kx - G6 / 2 + nx, ky + G6 / 2 + ny, S, 1);
      if (on(f, 46, 49)) rect(B, px - G6 / 2 - 5 * S, cy - S, 5 * S, D, 1, tab(f, 46, [0.5, 0.5, 0.2]));
      if (on(f, 58, 61)) rect(B, kx - G6 / 2, ky - G6 / 2 - 4 * S, D, 4 * S, 1, tab(f, 58, [0.5, 0.5, 0.2]));
      /* the standby light */
      var vis = !on(f, 10, 14), dw = D, dh = D, dy = cy;
      if (on(f, 24, 26)) { dw = dh = D - 2; }
      if (f >= 24 && f < 36) dy = cy - tab(f, 24, [0, 0, 2, 2, 2, 1, 0, 0, 0, 0, -1, -1]);
      if (f >= 36) {
        dy = cy - pop * tab(f, 36, [0.22, 0.52, 0.8, 1.0, 1.12, 1.16, 1.14, 1.06, 1]);
        if (f < 40) { dw = D - 2; dh = D + S; }
        if (f === 44) { dw = D + 2; dh = D - 2; }
        if (on(f, 37, 41)) rect(B, cx - S / 2, dy + D / 2, S, cy - dy - S, 3, tab(f, 37, [0.5, 0.5, 0.2, 0.2]));
      }
      if (f >= 60) dy = dRow;
      if (press) { dw = dh = D + 2; }
      if (vis) box(B, dx + nx, dy + ny, dw, dh, 3);
      return B;
    }

    /* ---------- the icon unfolds into the word ---------- */
    if (f < 108) {
      /* first it lines up at icon size, then steps down to word size */
      var p = snap(f, 98, 6), z = f < 103 ? S : f < 106 ? Math.max(s, S - 1) : s;
      var ic = { K: [cx - P, cy - P], dot: [cx + P, cy - P], t: [cx - P, cy + P], O: [cx + P, cy + P] };
      var bz = cy - Math.floor(11 * z / 2) + 8 * z, uc = { K: [3, 3], dot: [9, 1], t: [14, 3], O: [21, 3] };
      var at = function (n) { return [mix(ic[n][0], cx + (uc[n][0] - 12) * z, p), mix(ic[n][1], bz - uc[n][1] * z, p)]; };
      var a = at('K'); letter(B, 'K', a[0] - 3 * z, a[1] + 3 * z, z, 1);
      a = at('t'); letter(B, 'p', a[0] - 3 * z, a[1] + 3 * z, z, 1);
      a = at('O'); letter(B, 'o', a[0] - 3 * z, a[1] + 3 * z, z, 1);
      a = at('dot'); box(B, a[0], a[1], 2 * z, 2 * z, 3);
      return B;
    }

    /* ---------- the word ---------- */
    var pos = {}, sy = { k: 1, r: 1, y: 1, o: 1, d: 0, T: 0, t: 1, O: 1 }, ly = { k: 0, r: 0, y: 0, o: 0, t: 0, O: 0 };
    var col = 3, q0 = 0, tDir = '', tAmt = 0, tUp = 0, oUp = 0, dotY = base - s, dW = d, dH = d, dotOn = true, dotX = null, trail = 0;
    function go(from, to, at, n, names) {
      var p = snap(f, at, n);
      (names || Object.keys(L[to])).forEach(function (m) {
        if (m === 'W') return;
        var a = L[from][m] === undefined ? X(to, m) : X(from, m), b = L[to][m] === undefined ? a : X(to, m);
        pos[m] = mix(a, b, p);
      });
    }
    var mult = H < 70 ? 0.75 : 1;

    if (f < 144) {
      if (f < 111) go('c0', 'c1', 107, 4); else if (f < 114) go('c1', 'c2', 110, 4); else go('c2', 'full', 113, 5);
      sy.r = grow(f, 108); sy.y = grow(f, 111); sy.o = grow(f, 114);
      col = f < 120 ? 3 : 1;
      if (on(f, 120, 123)) { dW = dH = d + 2; }
      if (f >= 138) { tUp = tab(f, 138, [1, 2, 0]); if (on(f, 140, 144)) { tDir = 'l'; tAmt = 1; } }
      if (on(f, 140, 144)) { var w = tab(f, 140, [2, 3, 1, -4]); pos.t += w; pos.O += w; if (f === 143) { col = 3; dW = d - 1; dH = d + 2; } }
    } else if (f < 168) {
      go('full', 'shut', 143, 4);
      var rec = tab(f, 144, [-3, -4, -2, 0, 1, 0]); ['k', 'r', 'y', 'o'].forEach(function (m) { pos[m] += rec; });
      pos.t = Math.max(pos.t, pos.o + 7 * s); pos.O = pos.t + 7 * s;
      if (on(f, 144, 147)) { tDir = 'l'; tAmt = 1; }
      dotX = X('word', 'dot') + s; q0 = f - 143; dotY = base - s - (10.8 * q0 - 0.45 * q0 * q0) * mult;
      if (q0 < 5 || q0 > 19) { dH = d + 3; dW = d - 1; } trail = q0 < 6 ? 1 : 0;
    } else if (f < 207) {
      go('shut', 'word', 167, 6);
      pos.d = pos.d; dotX = X('word', 'dot') + s;
      if (f < 170) { dW = d + 4; dH = d - 2; dotY = base - (d - 2) / 2; }
      else dotY = mix(base - s, base - 3 * s, snap(f, 170, 4));
      var rg = tab(f, 170, [0, 0.2, 0.5, 1]); if (f >= 206) rg = 0.5;
      if (rg) letter(B, 'o', X('word', 'q'), base, s, 1, 1, rg);
      sy.d = f < 203 ? grow(f, 173) : fold(f, 203); sy.T = f < 202 ? grow(f, 176) : fold(f, 202);
      if (on(f, 198, 207)) oUp = tab(f, 198, [1, 2, 2, -1, -1, -1, 0, 0, 0]);
      if (on(f, 174, 180)) ly.o = 0;
    } else if (f < 228) {
      go('word', 'gap', 206, 7);
      if (f === 207) letter(B, 'o', X('word', 'q'), base, s, 1, 1, 0.2);
      q0 = f - 206; dotX = mix(X('word', 'dot') + s, X('late', 'dot') + s, q0 / 22);
      dotY = mix(base - 3 * s, base - s, q0 / 22) - (10.5 * q0 - 10.5 / 22 * q0 * q0) * mult;
      if (q0 < 5 || q0 > 17) { dH = d + 3; dW = d - 1; } trail = q0 < 6 ? 1 : 0;
    } else if (f < 252) {
      go('gap', 'late', 227, 5);
      dotX = null; var b2 = tab(f, 228, [0, 0, 3, 5, 5, 3, 0, 0, 1, 1, 0]);
      if (f < 230) { dW = d + 4; dH = d - 2; dotY = base - (d - 2) / 2; } else dotY = base - s - b2;
      if (f >= 245) { tUp = tab(f, 245, [1, 2, 0]); if (f >= 247) { tDir = 'l'; tAmt = 1; } }
      if (f >= 247) { var w2 = tab(f, 247, [2, 4, 5, 2, -5]); pos.t += w2; pos.O += w2; pos.dot += w2; }
    } else if (f < 312) {
      go('late', 'full', 251, 1);
      var rec2 = tab(f, 252, [-3, -4, -3, -1, 1, 0]); ['k', 'r', 'y', 'o', 'dot', 't', 'O'].forEach(function (m) { pos[m] += rec2; });
      if (on(f, 252, 255)) { tDir = 'l'; tAmt = 1; }
      col = f < 254 ? 3 : 1;
      if (on(f, 254, 257)) { dW = dH = d + 2; }
      ly.o = hop(f, 254); ly.t = hop(f, 254); ly.y = hop(f, 256); ly.O = hop(f, 256); ly.r = hop(f, 258); ly.k = hop(f, 260);
      if (on(f, 252, 261)) ring(B, X('full', 'dot') + s, base - 3 * s, tab(f, 252, [26, 34, 42, 50, 58, 66, 74, 82, 90]) * mult, 2, 2, tab(f, 252, [0.7, 0.7, 0.45, 0.45, 0.45, 0.2, 0.2, 0.2, 0.2]));
      if (on(f, 288, 292) && !o.still) dotOn = false;
    } else {
      go('full', 'full', 0, 1);
      sy.k = fold(f, 312); sy.O = fold(f, 312); sy.r = fold(f, 314); sy.t = fold(f, 314); sy.y = fold(f, 316); sy.o = fold(f, 318);
      col = f < 322 ? 1 : 3;
      if (f >= 323) {
        var h2 = snap(f, 322, 6), g2 = tab(f, 323, [d, d, d + 1, d + 2, 2 * S, 2 * S + 2, 2 * S + 2, 2 * S]);
        dotX = mix(X('full', 'dot') + s, cx, h2); dotY = mix(base - s, cy, h2) - tab(f, 323, [2, 5, 6, 5, 3, 1, 0]); dW = dH = g2;
      }
    }

    var kn = 'k', kh = 1;
    if (f < 112) { kh = tab(f, 107, [6, 6, 8, 9, 8]) / 8; }
    if (f < 108.5 && f < 108) kn = 'K';
    if (sy.k > 0 && pos.k !== undefined) {
      if (f < 112) { /* the stem grows out of the K */
        letter(B, 'K', pos.k, base, s, 1); rect(B, Math.round(pos.k), base - Math.round(8 * s * kh), 2 * s, Math.round(8 * s * kh), 1);
      } else letter(B, 'k', pos.k, base + ly.k, s, 1, sy.k);
    }
    if (sy.r > 0 && pos.r !== undefined) letter(B, 'r', pos.r, base + ly.r, s, 1, sy.r);
    if (sy.y > 0 && pos.y !== undefined) letter(B, 'y', pos.y, base + ly.y, s, 1, sy.y);
    if (sy.o > 0 && pos.o !== undefined) letter(B, 'o', pos.o, base + ly.o, s, 1, sy.o);
    if (sy.d > 0) letter(B, 'd', X('word', 'd'), base, s, 1, sy.d);
    if (sy.T > 0) letter(B, 't', X('word', 'T'), base, s, 1, sy.T);
    if (sy.t >= 1 && sy.t < 1.01) dpad(B, pos.t, base + ly.t, s, f >= 109, tDir, tAmt, tUp); else if (sy.t > 0) letter(B, 't', pos.t, base, s, 1, sy.t);
    if (sy.O >= 1 && sy.O < 1.01) key(B, 'o', pos.O, base + ly.O, s, oUp); else if (sy.O > 0) letter(B, 'o', pos.O, base, s, 1, sy.O);
    if (dotX === null) dotX = pos.dot + s;
    if (trail) rect(B, Math.round(dotX - s / 2), Math.round(dotY + dH / 2), s, 14, 3, 0.5);
    if (dotOn) box(B, dotX, dotY, dW, dH, col);
    return B;
  }

  /* Grid -> compact SVG path, one path per colour. Runs that repeat on the next row are merged. */
  function paths(B, crop) {
    var c = crop || [0, 0, B.W, B.H], out = ['', '', '', ''], v, x, y, open = {};
    for (y = c[1]; y <= c[1] + c[3]; y++) {
      var now = {};
      if (y < c[1] + c[3]) for (x = c[0]; x < c[0] + c[2];) {
        v = B.b[y * B.W + x]; var x0 = x; while (x < c[0] + c[2] && B.b[y * B.W + x] === v) x++;
        if (v) now[v + '|' + x0 + '|' + (x - x0)] = 1;
      }
      Object.keys(open).forEach(function (k) {
        if (!now[k]) { var a = k.split('|'), y0 = open[k]; out[+a[0]] += 'M' + (a[1] - c[0]) + ' ' + (y0 - c[1]) + 'h' + a[2] + 'v' + (y - y0) + 'h-' + a[2] + 'z'; delete open[k]; }
      });
      Object.keys(now).forEach(function (k) { if (open[k] === undefined) open[k] = y; });
    }
    return out;
  }
  return { GL: GL, L: L, DESC: DESC, FRAMES: FRAMES, FPS: FPS, HOLD_END: HOLD_END, buf: buf, rect: rect, letter: letter, key: key, dpad: dpad, box: box, render: render, paths: paths };
})();
