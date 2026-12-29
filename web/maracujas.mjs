const NS = 'http://www.w3.org/2000/svg'
const LOOP = 8, BOIL_FPS = 8, VARIANTS = 4, WIDTH = 7.6
const INK = 'ink', PULP = 'pulp', SEED = 'seed'
const {PI, sin, cos} = Math, TAU = PI * 2
function clamp(x) { return x < 0 ? 0 : x > 1 ? 1 : x; }
function prog(t, a, b) { return clamp((t - a) / (b - a)); }
function ease(x) { return clamp(x * x * x * (x * (x * 6 - 15) + 10)); }
function step(t, a, b) { return ease(prog(t, a, b)); }
function win(t, a, b, c, d) { return step(t, a, b) * (1 - step(t, c, d)); }
function mix(a, b, k) { return a + (b - a) * k; }
function f(n) { return Math.round(n * 10) / 10; }
function el(tag, parent, attrs) {
  let e = document.createElementNS(NS, tag)
  for (let k in attrs) e.setAttribute(k, attrs[k])
  parent.appendChild(e); return e
}
function hash(n) { let x = sin(n * 127.1 + 11.7) * 43758.5453; return (x - Math.floor(x)) * 2 - 1; }
function noise(x, seed) {
  let i = Math.floor(x), u = x - i; u = u * u * (3 - 2 * u)
  return mix(hash(i + seed * 57.3), hash(i + 1 + seed * 57.3), u)
}
function parse(s) {
  return s.trim().split(/\s+/).map(function (p) { return p.split(',').map(Number); })
}
function strokes(list) {
  let out = []
  list.forEach(function (s) {
    let last = null
    s.split('|').forEach(function (part) {
      let p = parse(part); if (last) p.unshift(last)
      last = p[p.length - 1]; out.push(p)
    })
  })
  return out
}
function curve(p, closed) {
  let n = p.length, out = [], m = closed ? n : n - 1
  function at(i) { return closed ? p[(i + n) % n] : p[Math.max(0, Math.min(n - 1, i))]; }
  for (let i = 0; i < m; i++) {
    let a = at(i - 1), b = at(i), c = at(i + 1), d = at(i + 2)
    let k = Math.max(1, Math.round(Math.hypot(c[0] - b[0], c[1] - b[1]) / 5))
    for (let j = 0; j < k; j++) {
      let u = j / k, q = [0, 1].map(function (z) {
        return 0.5 * (2 * b[z] + (c[z] - a[z]) * u + (2 * a[z] - 5 * b[z] + 4 * c[z] - d[z]) * u * u +
          (3 * b[z] - a[z] - 3 * c[z] + d[z]) * u * u * u)
      })
      out.push(q)
    }
  }
  out.push(closed ? out[0].slice() : p[n - 1].slice())
  return out
}
function poly(p) { return 'M' + p.map(function (q) { return f(q[0]) + ' ' + f(q[1]); }).join('L') + 'Z'; }
function ribbon(c, seed, w, from, to) {
  let N = c.length - 1, a = Math.round((from || 0) * N), b = Math.round((to == null ? 1 : to) * N)
  if (b - a < 1) return ''
  let L = [], R = [], first, lastA
  for (let i = a; i <= b; i++) {
    let p = c[Math.max(0, i - 1)], q = c[Math.min(N, i + 1)]
    let ang = Math.atan2(q[1] - p[1], q[0] - p[0]), nx = -sin(ang), ny = cos(ang)
    let drift = noise(i / 9, seed) * 0.9
    let h1 = w / 2 + noise(i / 1.7, seed + 3) * 0.5, h2 = w / 2 + noise(i / 1.7, seed + 7) * 0.5
    let x = c[i][0] + nx * drift, y = c[i][1] + ny * drift
    L.push([x + nx * h1, y + ny * h1]); R.push([x - nx * h2, y - ny * h2])
    if (i === a) first = [x, y, ang]; lastA = [x, y, ang]
  }
  function cap(e, start) {
    let o = []
    for (let k = 1; k < 5; k++) {
      let g = e[2] + (start ? -PI / 2 : PI / 2) - k * PI / 5
      o.push([e[0] + cos(g) * w / 2, e[1] + sin(g) * w / 2])
    }
    return o
  }
  return poly(L.concat(cap(lastA, false), R.reverse(), cap(first, true)))
}
let boiling, seedCount, stage, serial = 0
function register(parent, color, make) {
  let v = []; for (let i = 0; i < VARIANTS; i++) v.push(make(i))
  let node = el('path', parent, { class: color, d: v[0] })
  boiling.push([node, v]); return node
}
function line(parent, list, closed, w) {
  let cs = strokes(list).map(function (p) { return curve(p, closed); }), s = seedCount; seedCount += 40
  return register(parent, INK, function (i) {
    return cs.map(function (c, k) { return ribbon(c, s + k + i * 211, w || WIDTH); }).join('')
  })
}
function shape(parent, pts, color, soft) {
  let c = soft === false ? parse(pts) : curve(parse(pts), true), s = seedCount; seedCount += 40
  return register(parent, color, function (i) {
    return poly(c.map(function (p, k) {
      return [p[0] + noise(k / 5, s + i * 211) * 0.8, p[1] + noise(k / 5, s + 9 + i * 211) * 0.8]
    }))
  })
}
function drawable(parent, list) {
  let cs = strokes(list).map(function (p) { return curve(p); }), s = seedCount; seedCount += 40
  let node = el('path', parent, { class: INK }), old = ''
  return function (a, b, v) {
    let d = b - a < 0.02 ? '' : cs.map(function (c, k) { return ribbon(c, s + k + v * 211, WIDTH, a, b); }).join('')
    if (d !== old) { node.setAttribute('d', d); old = d; }
  }
}
function circle(cx, cy, r) {
  let o = []; for (let i = 0; i < 12; i++) o.push(f(cx + cos(i * TAU / 12) * r) + ',' + f(cy + sin(i * TAU / 12) * r))
  return o.join(' ')
}
function group(parent, x) { return el('g', parent, x ? { transform: 'translate(' + x + ' 0)' } : {}); }
function clipGroup(parent, name) {
  let c = el('clipPath', parent, { id: 'suco' + serial + name })
  return { path: el('path', c, {}), g: el('g', parent, { 'clip-path': 'url(#' + 'suco' + serial + name + ')' }) }
}
function liquid(node, x0, x1, y, bottom, amp, phase, len, slope) {
  let d = 'M' + x0 + ' ' + bottom, mid = (x0 + x1) / 2
  for (let x = x0; x <= x1; x += 6) {
    let w = sin((x - x0) / len * TAU + phase) * amp + sin((x - x0) / len * TAU * 0.53 - phase + 1) * amp * 0.35
    d += 'L' + x + ' ' + f(y + w + (x - mid) * (slope || 0))
  }
  node.setAttribute('d', d + 'L' + x1 + ' ' + bottom + 'Z')
}
function half(parent, w) {
  shape(parent, '389,256 393,269 402,281 417,290 437,294 458,291 477,281 491,263 497,241 496,221 489,208 470,204 430,212 400,232', PULP)
  line(parent, ['389,252 392,241 402,229 420,217 442,208 465,204.5 480,207 488.5,216 486,229 471,245 441,260 412,266.5 396,264'], true, w)
  ;[[419.5, 233], [449.5, 219.5], [467, 223], [437, 236], [456, 237], [413, 250], [433, 250]].forEach(function (s) {
    let o = []; for (let i = 0; i < 9; i++) {
      let g = i * TAU / 9, x = cos(g) * 6.4, y = sin(g) * 4.9
      o.push(f(s[0] + x * 0.94 + y * 0.34) + ',' + f(s[1] - x * 0.34 + y * 0.94))
    }
    shape(parent, o.join(' '), SEED)
  })
}
function build1() {
  let s1 = group(stage, 0), jar1 = el('g', s1, {})
  line(jar1, ['304,296 310,288 322,281.5 345,277 370,275 401,274 440,275.5 470,280 488,286 497,291 500,297'])
  let hand1 = el('g', s1, {})
  let handR = drawable(hand1, [
    '649,136 625,125 595,117 565,114 535,116 505,123 475,135 452,152 439,173 434,196 433,204',
    '501,142 480,153 460,168 444,187 437,200',
    '452,203 467,188 485,176 505,167 520,166 528,167 | 530,178 526,192 515,206 504,220 501,232 506,237 516,235 535,223 560,202 575,186 585,177 | 590,175 605,179 625,188 645,197',
    '481,200 487,182', '491,204 498,192 507,184 518,178'
  ])
  let fruit1 = el('g', s1, {}); half(fruit1)
  let front1 = el('g', s1, {})
  shape(front1, '341,502 370,504 403,505 435,504 462,502 478,535 497,604 475,611 440,614 403,615 365,614 330,611 308,605 326,535', PULP, false)
  line(front1, [
    '304,296 312,304 330,310 360,314.5 400,316 440,314.5 470,310.5 490,304.5 500,297',
    '303,298 305,320 308,350 313,385 319,420 326,458 333,482 341,496',
    '499,298 498,322 494,360 488,400 482,440 477,465 471,483 462,497',
    '341,499 370,503 403,504 435,503 462,499',
    '500,324 518,325 532,333 540,346 542,365 539,392 532,416 520,437 502,453 482,459',
    '342,373 366,373', '348,415 369,415', '354,456 375,456',
    '340,501 334,512 326,535 318,565 308,602', '463,501 470,512 478,535 487,565 497,602',
    '304,606 330,611 365,614.5 403,615 440,614.5 475,611 501,606'
  ])
  line(front1, [circle(403, 558.5, 23.5)], true)
  let ticks1 = drawable(s1, ['353,105 361,134', '387,98 385,128'])
  let lid1 = el('g', s1, {})
  shape(lid1, '281,192 273,187 264,185 253,188 243,196 238,207 239,216 243,222 262,210', PULP)
  let LID = '213,297 222,297 245,285 275,266 305,243 335,215 352,196 359,182 358,173 348,170 330,171 305,179 283,190 265,203 245,219 228,238 215,259 207,282 207,291'
  shape(lid1, LID, PULP); line(lid1, [LID], true)
  line(lid1, [
    '281,192 273,187 264,185 253,188 243,196 238,207 239,216 243,222',
    '108,264 124,252 140,229 157,198 172,177 187,165 205,159 220,162 232,168',
    '196,181 209,174 222,172 235,174 244,181 249,188',
    '241,189 225,187 210,192 200,203 197,216 | 215,214 232,211',
    '231,236 215,243 195,257 177,266 | 165,284 148,303 128,318'
  ])
  function scene1(t, v) {
    let open = win(t, 0.12, 0.85, 1.62, 2.2), arc = sin(PI * open)
    let x = mix(401, 284, open), y = mix(292, 233, open) - arc * 46
    lid1.setAttribute('transform', 'translate(' + f(x) + ' ' + f(y) + ') rotate(' + f(39 * (1 - Math.pow(open, 1.5))) +
      ') scale(' + mix(1.07, 1, open).toFixed(3) + ') translate(-284 -233)')
    let tk = step(t, 0.45, 0.65), tk2 = step(t, 0.95, 1.2); ticks1(tk2, tk, v)
    handR(0, win(t, 0.3, 0.85, 1.4, 1.85), v)
    let near = step(t, 0.45, 1.1), away = step(t, 1.25, 1.85)
    let hx = 46 * (1 - near) + 40 * away, hy = -52 * (1 - near) - 46 * away
    hand1.setAttribute('transform', 'translate(' + f(hx) + ' ' + f(hy) + ')')
    let fall = prog(t, 1.14, 1.46), b = prog(t, 1.46, 1.74)
    let fy = fall * fall * 206 - 4 * b * (1 - b) * 15, fx = -36 * step(t, 1.12, 1.5)
    let s = step(t, 0.42, 0.75) * (1 - step(t, 2.2, 2.55))
    fruit1.setAttribute('transform', s < 0.01 ? 'scale(0)' : 'translate(' + f(441 + hx * (t < 1.2 ? 1 : 0) + fx) + ' ' +
      f(248 + (t < 1.14 ? hy : 0) + fy) + ') rotate(' + f(18 * step(t, 1.14, 1.7) + 90 * step(t, 2.2, 2.6)) +
      ') scale(' + s.toFixed(3) + ') translate(-441 -248)')
    let q = 0; [1.46, 2.16].forEach(function (h) { let u = t - h; if (u > 0 && u < 0.45) q += sin(u * 28) * Math.exp(-u * 9) * (1 - u / 0.45); })
    let sq = 'translate(401 614) scale(' + (1 + q * 0.012).toFixed(4) + ' ' + (1 - q * 0.016).toFixed(4) + ') translate(-401 -614)'
    jar1.setAttribute('transform', sq); front1.setAttribute('transform', sq)
  }
  return scene1
}
function build2() {
  let FX = 980, FY = 392, FS = 2.1, s2 = group(stage, 0), fruit2 = el('g', s2, {})
  half(fruit2, WIDTH / FS)
  let orbit = el('g', s2, {})
  function arcPts(r, a0, a1) {
    let o = []; for (let i = 0; i <= 5; i++) { let g = mix(a0, a1, i / 5) * PI / 180; o.push(f(cos(g) * r) + ',' + f(sin(g) * r)); }
    return o.join(' ')
  }
  let spinLines = drawable(orbit, [arcPts(147, 160, 192), arcPts(171, 156, 184), arcPts(147, -20, 12), arcPts(171, -24, 4)])
  function scene2(t, v) {
    let k = step(t, 2.35, 4.45), wind = -9 * win(t, 2.15, 2.4, 2.4, 2.75)
    let pop = 1 + 0.045 * win(t, 2.35, 2.8, 3.9, 4.45)
    fruit2.setAttribute('transform', 'translate(' + FX + ' ' + FY + ') rotate(' + f(360 * k + wind) + ') scale(' +
      (FS * pop).toFixed(4) + ') translate(-442 -248)')
    orbit.setAttribute('transform', 'translate(' + FX + ' ' + FY + ') rotate(' + f(-50 + 150 * k) + ')')
    spinLines(step(t, 3.75, 4.2), step(t, 2.65, 3.05), v)
  }
  return scene2
}
function build3() {
  let s3 = group(stage, 420), body3 = el('g', s3, {})
  let c3 = clipGroup(body3, 'a'), liq3 = el('path', c3.g, { class: PULP })
  c3.path.setAttribute('d', poly(parse('984,257 985,290 991,335 999,385 1007,430 1014,463 1021,481 1028,490 1050,493 1087,495 1120,493 1145,490 1152,481 1159,463 1166,430 1174,385 1182,335 1188,290 1189,257')))
  shape(body3, '1027,491 1050,494 1087,496 1120,494 1146,491 1162,522 1183,601 1165,608 1130,612 1087,613 1045,612 1010,608 988,601 1010,522', PULP, false)
  line(body3, [
    '983,257 985,290 991,335 999,385 1007,430 1014,463 1021,481 1028,489',
    '1190,257 1188,290 1182,335 1174,385 1166,430 1159,463 1152,481 1145,490',
    '1027,490 1050,493 1087,494.5 1120,493 1146,490',
    '1190,284 1207,287 1221,298 1228,318 1225,350 1215,378 1200,400 1188,412 1172,418',
    '1023,357 1047,357', '1028,399 1050,399', '1034,440 1056,440',
    '1026,490 1018,500 1010,522 1000,555 989,598', '1146,490 1154,500 1162,522 1172,555 1182,598',
    '984,603 1010,608 1045,612 1087,613.5 1130,612 1165,608 1188,603'
  ])
  line(body3, [circle(1086, 552, 24)], true)
  let lid3 = el('g', body3, {})
  shape(lid3, '1062,212 1063,201 1072,191 1086,188 1101,191 1110,201 1111,212', PULP, false)
  let LID3 = '979,246 986,235 1005,222 1035,214 1065,211 1087,210.5 1110,211 1140,215 1170,224 1187,235 1194,246 1189,254 1165,259 1130,263 1087,264 1045,263 1010,259 985,254'
  shape(lid3, LID3, PULP); line(lid3, [LID3], true)
  line(lid3, ['1062,210 1063,201 1072,191 1086,188 1101,191 1110,201 1111,210'])
  let shakeL = drawable(s3, ['899,330 895,350 898,370 904,382 911,391', '925,326 922,345 926,365 938,385'])
  let shakeR = drawable(s3, ['1265,381 1261,397 1252,415 1237,433', '1289,392 1284,410 1276,428 1262,447'])
  function scene3(t, v) {
    let e = win(t, 4.25, 4.7, 5.6, 6.15)
    let x = (sin(t * TAU * 9) + sin(t * TAU * 5.5) * 0.5) * 1.5 * e, r = sin(t * TAU * 7) * 0.42 * e
    body3.setAttribute('transform', 'translate(' + x.toFixed(2) + ' 0) rotate(' + r.toFixed(3) + ' 1087 613)')
    lid3.setAttribute('transform', 'translate(0 ' + (-Math.abs(sin(t * TAU * 6)) * 2.2 * e).toFixed(2) + ')')
    let ph = TAU * (2 * t / LOOP + 4 * step(t, 4.2, 6.3))
    liquid(liq3, 975, 1197, 317, 505, 4 + 3.5 * e, ph, 66, sin(t * TAU * 1.5) * 0.055 * e)
    let a = step(t, 5.65, 6.0), b = step(t, 4.4, 4.75); shakeL(a, b, v); shakeR(a, b, v)
    let p = f(sin(t * TAU * 2.5) * 3.5 * e)
    shakeL.g(-p); shakeR.g(p)
  }
  ;[shakeL, shakeR].forEach(function (d, i) {
    let node = s3.children[s3.children.length - 2 + i]
    d.g = function (x) { node.setAttribute('transform', 'translate(' + x + ' 0)'); }
  })
  return scene3
}
function build4() {
  let s4 = group(stage, 318)
  line(s4, ['1564,460 1572,452 1595,447 1638,445 1680,448 1700,453 1711,460'])
  let c4j = clipGroup(s4, 'b'), liq4 = el('path', c4j.g, { class: PULP })
  let stream = el('path', s4, { class: PULP })
  let c4g = clipGroup(s4, 'c'), liqG = el('path', c4g.g, { class: PULP })
  let GLASS = '1565,462 1570,500 1577,550 1584,597 1591,607 1603,611 1638,613 1673,611 1685,606 1691,597 1698,550 1705,500 1709,462'
  c4g.path.setAttribute('d', poly(curve(parse(GLASS))))
  line(s4, ['1564,460 1575,466 1600,471 1638,472.5 1675,471 1698,466 1711,460', GLASS])
  let jar4 = el('g', s4, {})
  shape(jar4, '1957,350 2004,367 2000,388 1983,410 1960,435 1935,457 1901,475 1875,427 1895,410 1918,391 1940,371', PULP, false)
  line(jar4, [
    '1689,325 1692,305 1705,278 1728,248 1760,218 1795,189 1820,174 1836,169 1841,171',
    '1839,172 1830,188 1810,212 1780,243 1750,270 1715,301 1690,326',
    '1841,171 1868,198 1895,230 1920,265 1950,307 1959,322 1960,335 1956,348',
    '1957,349 1940,370 1918,390 1895,409 1875,424 1858,428 1843,424 1815,406 1780,382 1750,357 1728,342 1710,334 1695,333 1687,328',
    '1870,196 1878,183 1890,177 1903,176 1917,181', '1965,247 1970,265 1966,283 1952,305',
    '1958,348 1980,357 2003,366 | 2007,372 2000,388 1983,410 1960,435 1935,457 1912,471 1901,476 1897,471 | 1888,455 1874,428',
    '1802,330 1785,347', '1833,356 1818,371', '1866,380 1851,396',
    '2047,117 2025,121 2000,122 1975,120 1955,122 1935,130 1915,145 1902,165 1898,185 1895,200 1899,212 1908,216 1920,210 1932,195 1939,178',
    '1901,185 1906,192 1916,184 1925,171 1937,160',
    '1915,217 1918,229 1930,236 1945,229 1957,213 1962,202 1972,197',
    '1952,188 1949,203 1941,217 1931,231',
    '1937,239 1940,248 1949,253 1960,246 1971,232 1973,215 1971,200',
    '1965,243 1980,234 1997,216 2010,196 2018,183 | 2040,178 2062,176'
  ])
  let INNER = parse('1690,328 1836,171 1868,199 1895,231 1920,266 1950,308 1958,322 1959,335 1956,348 1940,369 1918,389 1895,408 1875,423 1858,427 1843,423 1815,405 1780,381 1750,356 1728,341 1710,333')
  let PX = 1935, PY = 215, REST = 40, SPILL = 14, END = 1
  function pose(deg, lift) {
    let c = cos(deg * PI / 180), s = sin(deg * PI / 180)
    return function (p) { let x = p[0] - PX, y = p[1] - PY; return [PX + x * c - y * s, PY + x * s + y * c + lift]; }
  }
  function areaBelow(P, y) {
    let o = [], a = 0, i
    for (i = 0; i < P.length; i++) {
      let p = P[i], q = P[(i + 1) % P.length], pi = p[1] >= y, qi = q[1] >= y
      if (pi) o.push(p)
      if (pi !== qi) o.push([p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]), y])
    }
    for (i = 0; i < o.length; i++) { let m = o[i], n = o[(i + 1) % o.length]; a += m[0] * n[1] - n[0] * m[1]; }
    return Math.abs(a) / 2
  }
  function capacity(deg) { let P = INNER.map(pose(deg, 0)); return areaBelow(P, P[0][1]); }
  function levelFor(P, vol) {
    let a = 100, b = 520
    for (let i = 0; i < 14; i++) { let m = (a + b) / 2; if (areaBelow(P, m) > vol) a = m; else b = m; }
    return (a + b) / 2
  }
  let V0 = capacity(SPILL), V1 = capacity(END)
  function tilt(t) {
    if (t < 7.2) return mix(mix(REST, SPILL, step(t, 5.7, 6.45)), END, prog(t, 6.3, 7.2) * prog(t, 6.3, 7.2) * (3 - 2 * prog(t, 6.3, 7.2)))
    return mix(END, REST, step(t, 7.22, 8))
  }
  function volume(t) {
    if (t < 5.6) return mix(V1, V0, step(t, 0.3, 4.6))
    return t < 7.2 ? Math.max(V1, Math.min(V0, capacity(tilt(t)))) : V1
  }
  function filled(t) {
    if (t < 5.6) return 1 - step(t, 0.3, 4.6)
    return clamp((V0 - volume(t - 0.24)) / (V0 - V1))
  }
  function scene4(t, v) {
    let deg = tilt(t), lift = 0, tr = pose(deg, lift), P = INNER.map(tr)
    jar4.setAttribute('transform', 'rotate(' + deg.toFixed(2) + ' ' + PX + ' ' + PY + ')')
    c4j.path.setAttribute('d', poly(P))
    let pour = win(t, 5.7, 6.4, 7.3, 8), y = levelFor(P, volume(t))
    liquid(liq4, 1560, 2040, y - 1, 620, 2.4 + 3 * pour, TAU * (2 * t / LOOP + 2 * step(t, 5.7, 8)), 78, sin((t - 5.7) * 5) * 0.03 * pour)
    let lv = filled(t), gy = mix(620, 520, lv), hit = win(t, 6.6, 6.8, 7.4, 7.9)
    liquid(liqG, 1555, 1723, gy, 625, 2.6 + 2.6 * hit, -TAU * (2 * t / LOOP + 2 * step(t, 6.5, 8)), 58, 0)
    let head = prog(t, 6.4, 6.72), tail = prog(t, 7.2, 7.5); head *= head; tail *= tail
    if (head - tail < 0.03) { stream.setAttribute('d', ''); return; }
    let lip = tr([1692, 322]), endY = Math.min(gy + 8, 606), L = [], R = [], N = 26
    for (let i = 0; i <= N; i++) {
      let u = mix(tail, head, i / N), yy = mix(lip[1], endY, u)
      let k = clamp((yy - lip[1]) / (445 - lip[1])), xx = 1640 + (lip[0] - 1640) * Math.pow(1 - k, 2.3)
      let dx = -(lip[0] - 1640) * 2.3 * Math.pow(1 - k, 1.3) / (445 - lip[1]), len = Math.hypot(dx, 1)
      let ends = Math.sqrt(clamp(Math.min(tail > 0 ? i / 2 : 1, head < 1 ? (N - i) / 2 : 1)))
      let w = (mix(9, 11.5, clamp(u * 3)) + noise(i / 3, 90 + v * 31) * 0.8) * Math.max(0.05, ends) * mix(1, 0.7, tail)
      L.push([xx + w / len, yy - w * dx / len]); R.push([xx - w / len, yy + w * dx / len])
    }
    stream.setAttribute('d', poly(L.concat(R.reverse())))
  }
  return scene4
}
const FRUIT = {"c":[623.9,567.5],"A":251.4,"B":149.9,"th":-0.4199,"body":[[719.2,378.3],[706.3,378.9],[694.0,380.3],[682.3,381.2],[670.6,383.0],[658.9,385.3],[646.7,388.0],[635.2,390.4],[624.1,393.2],[612.4,396.5],[600.4,400.0],[588.7,404.2],[577.8,408.0],[566.5,412.8],[555.3,417.8],[544.4,423.5],[533.6,429.0],[522.9,434.5],[512.4,440.9],[501.9,447.5],[491.9,454.5],[481.7,461.6],[471.7,469.0],[461.7,477.0],[451.5,484.5],[442.1,492.8],[433.3,500.9],[424.4,509.8],[416.3,519.4],[408.4,529.6],[401.0,539.7],[393.8,549.8],[387.1,560.5],[381.1,571.5],[375.7,582.7],[371.3,592.9],[367.9,605.0],[364.8,617.2],[364.9,628.9],[365.2,641.9],[367.1,654.1],[370.4,665.4],[374.9,676.6],[377.0,688.8],[379.9,701.3],[382.9,713.6],[388.1,725.3],[393.8,736.4],[399.8,747.3],[406.0,758.1],[413.5,768.7],[420.7,778.5],[428.5,788.2],[436.8,798.1],[445.6,807.2],[454.7,815.5],[464.1,823.7],[474.5,831.1],[485.2,838.3],[496.2,844.2],[506.7,850.4],[518.0,856.9],[529.1,861.9],[540.8,866.6],[552.6,870.5],[565.0,873.5],[577.3,875.8],[589.8,877.5],[602.4,878.3],[615.5,879.3],[626.9,878.9],[637.9,878.6],[650.7,877.0],[662.5,875.8],[674.6,873.0],[686.1,869.6],[698.4,866.2],[709.8,861.7],[720.8,857.1],[732.2,851.2],[742.4,845.1],[752.7,838.4],[762.6,831.6],[772.5,824.4],[781.8,816.1],[790.7,807.7],[798.9,798.6],[806.1,788.8],[814.2,779.8],[822.2,770.3],[829.7,760.0],[837.0,749.7],[844.0,739.0],[850.1,727.8],[855.9,716.8],[861.6,705.6],[866.1,693.6],[870.5,681.8],[875.1,670.1],[878.7,657.8],[881.3,645.6],[884.2,633.5],[886.2,621.4],[887.6,609.6],[889.0,597.6],[890.0,584.4],[890.5,571.2],[890.0,558.0],[888.4,545.2],[887.2,532.9],[885.5,520.6],[882.0,508.9],[878.7,497.0],[874.2,484.9],[870.0,474.1],[867.1,461.9],[862.7,450.6],[857.5,439.6],[850.7,429.0],[842.3,420.1],[833.4,412.2],[823.5,405.1],[813.4,398.5],[802.5,392.4],[791.0,387.2],[779.2,383.6],[767.9,381.6],[755.4,379.7],[742.4,378.2],[731.1,377.8]],"rim":[[722.0,375.1],[709.3,375.6],[696.5,376.6],[683.8,377.3],[672.2,379.4],[659.2,381.3],[647.2,384.3],[634.5,387.2],[622.1,390.4],[610.2,393.8],[598.4,397.3],[586.9,401.0],[575.4,405.6],[563.6,410.4],[552.3,415.3],[541.9,420.5],[530.8,426.1],[519.5,432.4],[508.8,438.7],[498.2,445.9],[487.8,453.3],[477.6,460.9],[467.0,468.9],[457.0,477.2],[446.3,486.1],[436.5,494.9],[427.7,503.9],[418.9,513.1],[410.9,522.5],[403.5,532.7],[396.2,543.2],[389.0,553.5],[382.4,564.6],[376.9,576.3],[371.7,587.5],[367.4,599.7],[364.6,611.5],[363.5,624.1],[362.4,637.2],[363.9,650.4],[366.8,663.1],[371.7,675.4],[377.8,686.7],[385.5,697.0],[394.2,706.9],[403.7,714.8],[414.0,722.0],[425.1,728.1],[436.6,733.6],[448.5,738.6],[460.2,742.3],[472.5,745.7],[484.8,748.0],[497.2,750.1],[509.6,752.0],[521.9,752.9],[533.8,754.0],[545.6,753.9],[558.8,754.1],[571.9,753.1],[584.2,752.0],[596.6,750.2],[609.7,747.9],[621.2,746.2],[633.9,742.9],[646.2,739.1],[659.0,735.5],[671.2,731.1],[682.4,726.9],[694.3,722.3],[706.1,717.0],[717.7,711.4],[729.4,705.1],[740.3,698.7],[751.5,692.0],[762.2,684.8],[772.6,676.9],[782.8,669.1],[792.7,660.8],[802.1,651.8],[811.4,642.6],[820.2,633.1],[828.4,622.6],[836.0,612.4],[843.0,601.5],[849.4,589.9],[855.4,578.7],[860.6,566.6],[864.9,554.5],[868.7,542.2],[871.7,529.0],[873.2,516.7],[875.0,503.6],[874.9,490.4],[872.8,477.5],[870.6,465.2],[866.8,452.8],[861.4,442.4],[855.3,431.7],[847.7,422.0],[839.0,413.6],[828.9,406.3],[818.9,398.6],[808.3,392.8],[797.0,386.9],[785.4,382.8],[772.4,380.1],[760.6,378.0],[747.6,376.1],[734.7,375.0]],"inner":[[715.0,394.6],[702.3,395.4],[690.4,396.5],[678.7,397.6],[666.0,399.9],[652.9,402.6],[640.7,405.7],[628.0,409.0],[615.8,412.3],[603.7,416.1],[592.6,420.2],[581.1,424.1],[569.2,428.8],[557.5,434.2],[546.0,439.8],[534.6,445.8],[523.5,452.2],[512.2,459.1],[501.7,466.4],[491.4,473.9],[481.2,481.8],[470.7,490.1],[461.0,498.5],[451.0,507.8],[441.9,516.9],[433.3,525.5],[425.2,535.2],[417.1,545.6],[409.5,556.0],[402.7,567.0],[396.8,578.4],[391.4,590.2],[386.8,601.7],[383.6,613.6],[381.6,627.0],[381.4,640.4],[383.4,653.5],[388.3,665.2],[393.5,676.8],[401.1,687.4],[410.5,696.4],[421.0,704.8],[432.4,711.2],[443.8,716.8],[455.6,721.8],[467.9,725.8],[480.1,728.6],[492.8,730.8],[505.8,733.0],[518.9,734.6],[532.8,735.3],[545.9,735.4],[558.7,735.3],[571.2,734.7],[584.3,733.3],[596.1,732.2],[608.2,729.7],[621.0,726.8],[632.8,724.1],[644.7,720.8],[656.1,717.3],[668.3,713.0],[680.4,708.6],[692.3,703.6],[704.2,698.1],[715.2,692.4],[726.1,686.4],[736.9,679.8],[747.9,672.8],[758.0,665.6],[768.4,657.7],[778.7,649.4],[788.0,640.5],[797.3,631.5],[806.1,621.9],[814.4,612.4],[821.3,601.6],[828.7,590.9],[835.0,579.5],[840.5,567.8],[845.2,555.9],[849.4,543.7],[852.4,530.9],[855.0,518.3],[856.2,505.4],[856.2,491.8],[854.0,479.5],[851.6,467.4],[847.3,455.0],[841.0,443.7],[832.7,433.5],[823.2,425.1],[813.0,417.8],[802.0,411.2],[790.4,405.7],[777.9,401.6],[765.2,398.9],[753.6,396.8],[741.1,395.7],[728.1,394.7]],"low":[[798.5,798.0],[791.3,803.1],[782.5,809.8],[773.8,816.2],[764.8,822.3],[755.6,828.0],[746.4,833.4],[737.1,838.5],[727.5,843.3],[717.8,847.6],[707.9,851.8],[698.0,855.5],[687.8,858.8],[677.5,861.5],[666.8,864.0],[656.3,866.2],[645.4,867.8],[634.3,869.0],[623.1,869.7],[612.4,870.0],[600.9,869.8],[589.8,869.0],[578.7,868.3],[567.6,866.6],[558.1,864.4],[547.0,862.4],[536.8,859.7],[526.6,856.7],[516.4,853.2],[508.7,851.2],[515.2,854.9],[524.6,859.7],[534.7,863.7],[544.6,867.5],[554.7,870.9],[565.4,873.2],[576.1,875.4],[586.8,877.2],[597.6,877.7],[608.1,878.6],[618.1,879.1],[628.8,878.3],[638.6,878.4],[648.9,877.0],[659.4,875.4],[669.5,874.1],[679.8,871.0],[689.6,868.5],[699.4,865.2],[708.7,861.8],[718.4,857.3],[728.2,853.0],[737.8,847.3],[746.6,842.0],[755.5,836.1],[763.8,830.1],[772.1,824.0],[779.7,817.4],[787.4,810.4],[794.4,803.0]],"seeds":[{"a":0.6988,"r":0.6122,"o":-3.0501,"p":[[47.8,-0.0],[41.8,8.2],[32.3,13.7],[22.1,17.5],[11.4,20.8],[0.7,23.1],[-10.7,23.5],[-21.7,22.1],[-31.8,18.4],[-39.7,11.0],[-42.0,0.5],[-38.0,-9.7],[-29.8,-17.2],[-19.9,-21.7],[-8.7,-23.9],[1.8,-23.7],[12.3,-21.3],[23.0,-18.5],[32.9,-14.2],[42.4,-8.8]]},{"a":1.5077,"r":0.5851,"o":-1.9359,"p":[[42.1,0.0],[36.4,8.4],[28.3,15.0],[19.2,19.9],[9.8,23.7],[-0.4,26.0],[-10.8,26.0],[-21.0,24.0],[-29.8,18.2],[-35.1,9.4],[-36.5,-0.8],[-34.3,-10.3],[-28.7,-18.4],[-19.7,-24.0],[-9.4,-25.7],[0.7,-25.1],[11.1,-23.1],[21.4,-19.7],[30.3,-15.5],[38.5,-9.2]]},{"a":2.4434,"r":0.5292,"o":-0.9378,"p":[[47.6,-0.0],[42.4,9.0],[32.6,14.6],[23.5,18.5],[12.9,21.6],[2.4,23.2],[-8.5,23.7],[-19.3,22.1],[-29.0,17.6],[-36.7,9.7],[-41.2,-0.4],[-39.2,-10.9],[-31.4,-18.7],[-21.9,-22.7],[-11.3,-23.7],[-0.0,-23.6],[10.4,-21.2],[20.7,-17.7],[30.7,-13.4],[40.1,-8.2]]},{"a":3.5296,"r":0.5857,"o":-0.1803,"p":[[49.5,0.0],[42.4,7.7],[32.2,12.6],[21.7,15.7],[11.5,19.1],[0.7,20.9],[-10.1,21.5],[-20.6,20.9],[-30.8,16.7],[-39.5,10.2],[-43.0,0.3],[-38.7,-9.2],[-30.0,-16.0],[-19.8,-19.3],[-9.2,-21.4],[1.0,-21.6],[12.6,-19.8],[22.6,-16.6],[33.1,-13.0],[42.4,-7.6]]},{"a":4.3516,"r":0.6036,"o":0.5888,"p":[[38.9,0.0],[35.6,8.6],[27.8,13.8],[19.0,18.1],[10.1,20.8],[0.8,22.7],[-8.5,23.5],[-17.9,22.0],[-26.7,18.4],[-32.9,10.9],[-34.8,1.8],[-32.1,-7.3],[-26.5,-14.8],[-18.8,-20.7],[-10.0,-23.7],[-0.5,-24.8],[9.3,-23.1],[18.2,-19.7],[26.0,-14.3],[33.1,-8.2]]},{"a":5.0692,"r":0.5762,"o":1.7463,"p":[[39.3,0.0],[35.8,8.5],[28.4,14.5],[20.1,19.1],[11.1,22.5],[1.0,24.3],[-8.6,24.1],[-17.7,21.4],[-25.5,16.4],[-30.6,8.6],[-33.7,-0.9],[-32.9,-10.5],[-28.0,-18.8],[-19.3,-23.2],[-9.9,-25.0],[-0.5,-23.6],[8.5,-21.0],[17.6,-17.8],[26.3,-13.2],[34.0,-7.5]]},{"a":5.9954,"r":0.5348,"o":2.5503,"p":[[46.8,-0.0],[41.4,8.1],[32.3,12.9],[22.5,16.9],[11.9,19.7],[1.1,21.1],[-9.3,21.3],[-19.5,18.9],[-29.1,15.2],[-36.0,8.6],[-40.9,-0.3],[-38.3,-10.4],[-30.4,-17.0],[-20.5,-20.8],[-9.9,-21.5],[0.5,-20.6],[10.5,-18.8],[20.4,-15.7],[30.3,-12.0],[39.7,-6.8]]}]}
const FRUIT_LOOP = 4, SWAY = 2.5, ROUGH = 0.9
const tiltCos = cos(FRUIT.th), tiltSin = sin(FRUIT.th)
function smooth(p, seed, amp) {
  let q = p.map(function (a, i) { return [a[0] + hash(i + seed) * amp, a[1] + hash(i + seed + 500) * amp]; })
  let n = q.length, d = 'M' + f((q[n - 1][0] + q[0][0]) / 2) + ' ' + f((q[n - 1][1] + q[0][1]) / 2)
  for (let i = 0; i < n; i++) {
    let a = q[i], b = q[(i + 1) % n]
    d += 'Q' + f(a[0]) + ' ' + f(a[1]) + ' ' + f((a[0] + b[0]) / 2) + ' ' + f((a[1] + b[1]) / 2)
  }
  return d + 'Z'
}
let contours
function fruitParts() {
  contours ||= [[FRUIT.body, 'peel'], [FRUIT.low, INK], [FRUIT.rim, INK], [FRUIT.inner, PULP]].map(([points, color], k) =>
    [color, Array.from({length: VARIANTS}, (_, i) => smooth(points, 1000 * k + 77 * i, points === FRUIT.low ? ROUGH * 0.5 : ROUGH))])
  const g = document.createElementNS(NS, 'g')
  const parts = contours.map(([color, drawings]) => [el('path', g, {class: color, d: drawings[0]}), drawings])
  return {g, parts, seeds: el('path', g, {class: SEED}), shown: 0}
}
function drawFruit(fruit, t) {
  const turn = t / FRUIT_LOOP * TAU
  const v = Math.floor(t * BOIL_FPS + 1e-6) % VARIANTS
  if (v !== fruit.shown) {
    for (const [node, drawings] of fruit.parts) node.setAttribute('d', drawings[v])
    fruit.shown = v
  }
  const n = FRUIT.seeds.length, u = (turn / TAU * n % n + n) % n, w = u - Math.floor(u)
  fruit.seeds.setAttribute('d', FRUIT.seeds.map((_, k) => {
    const j = (k + Math.floor(u)) % n, p = FRUIT.seeds[j], q = FRUIT.seeds[(j + 1) % n]
    const a = p.a + w * (((q.a - p.a) % TAU + TAU) % TAU), r = p.r + w * (q.r - p.r)
    const o = p.o + w * (((q.o - p.o) % TAU + TAU) % TAU), c = cos(o), s = sin(o)
    const x = cos(a) * r * FRUIT.A, y = sin(a) * r * FRUIT.B
    const X = FRUIT.c[0] + x * tiltCos - y * tiltSin, Y = FRUIT.c[1] + x * tiltSin + y * tiltCos
    return smooth(p.p.map((m, i) => {
      const lx = m[0] + w * (q.p[i][0] - m[0]), ly = m[1] + w * (q.p[i][1] - m[1])
      return [X + lx * c - ly * s, Y + lx * s + ly * c]
    }), 9000 + k * 60 + v * 777, ROUGH * 0.6)
  }).join(''))
  fruit.g.setAttribute('transform', 'translate(0 ' + (sin(turn * 2) * SWAY * 1.4).toFixed(2) + ') rotate(' + (sin(turn) * SWAY).toFixed(3) + ' 626 700)')
}

const STILL = [0.93, 3.35, 5.1, 7.05]
const FRAMES = ['96 84 572 548', '790 202 380 380', '1300 172 430 456', '1866 100 530 530']
const SEEDS = [1, 761, 1161, 1521]
const ACTS = [[[0.1, 2.7, 2.6]], [[2.1, 4.6, 2.5]], [[4.15, 6.4, 2.25]], [[0.3, 4.6, 0.7], [5.6, 8, 2.4]]]
const PAUSE = 0.4
const lasting = acts => acts.reduce((sum, [, , time]) => sum + time, 0)
const ROUND = lasting(ACTS.flat())
const calm = matchMedia('(prefers-reduced-motion:reduce)')
const wanted = new WeakMap(), live = new Map()
const PACE = 1000 / 24
let clock = 0, last = 0, pending = false, still = calm.matches
const watcher = new IntersectionObserver(entries => {
  for (const {target, isIntersecting} of entries) if (live.has(target)) live.get(target).seen = isIntersecting
  wake()
})
new MutationObserver(records => {
  for (const svg of live.keys()) if (!svg.isConnected) leave(svg)
  for (const {addedNodes} of records) for (const node of addedNodes) if (node.localName) for (const svg of [node, ...node.querySelectorAll('svg')]) enter(svg)
}).observe(document, {childList: true, subtree: true})
function quiet() {
  if (still !== calm.matches) {
    still = !still
    if (still) for (const item of live.values()) item.rest()
  }
  return still
}
function moving() {
  const front = document.querySelector('dialog[open]')
  return [...live].filter(([svg, item]) => item.seen && (!front || front.contains(svg)))
}
function tick(now) {
  pending = false
  if (quiet()) return
  clock += Math.min(0.1, (now - last) / 1000)
  last = now
  for (const [, item] of moving()) item.draw(clock)
  wake()
}
function wake() {
  if (pending || quiet() || !moving().length) return
  pending = true
  setTimeout(() => requestAnimationFrame(tick), PACE - 2)
}
calm.addEventListener('change', wake)
document.addEventListener('close', wake, true)
function canvas(name, box) {
  const svg = document.createElementNS(NS, 'svg')
  for (const [key, value] of Object.entries({class: name, viewBox: box, 'aria-hidden': 'true'})) svg.setAttribute(key, value)
  return svg
}
function animate(svg, draw, rest) {
  wanted.set(svg, {draw, rest})
  enter(svg)
}
function enter(svg) {
  const item = wanted.get(svg)
  if (!item || live.has(svg) || !svg.isConnected) return
  if (quiet()) item.rest()
  item.seen = false
  live.set(svg, item)
  watcher.observe(svg)
}
function leave(svg) {
  live.delete(svg)
  watcher.unobserve(svg)
}
function forget(svg) {
  wanted.delete(svg)
  leave(svg)
}
export function fruit(spinning = false) {
  const svg = canvas('fruit', '334 338 584 584'), parts = fruitParts()
  let nudged = 0
  svg.append(parts.g)
  svg.turn = t => drawFruit(parts, t)
  svg.nudge = () => { if (!quiet()) svg.turn(nudged += 0.09) }
  svg.spin = on => {
    if (on === wanted.has(svg)) return
    if (on) animate(svg, svg.turn, () => svg.turn(0))
    else {
      forget(svg)
      svg.turn(0)
    }
  }
  svg.turn(0)
  if (spinning) svg.spin(true)
  return svg
}
const builders = [build1, build2, build3, build4]
function drawing(name, box, picked) {
  const svg = canvas(name, box), drawings = []
  let shown = -1
  boiling = []
  stage = svg
  serial++
  for (const n of picked) { seedCount = SEEDS[n]; drawings.push([builders[n](), STILL[n]]) }
  const inked = boiling
  svg.seek = (t, beat = t ?? 0) => {
    const v = Math.floor(beat * BOIL_FPS) % VARIANTS
    if (v !== shown) {
      for (const [node, variants] of inked) node.setAttribute('d', variants[v])
      shown = v
    }
    for (const [draw, still] of drawings) draw(t ?? still, v)
  }
  svg.seek()
  return svg
}
export function scene(n, mode) {
  const svg = drawing('scene', FRAMES[n], [n]), acts = mode === 'once' ? ACTS[n].slice(-1) : ACTS[n]
  const before = mode ? 0 : lasting(ACTS.slice(0, n).flat()), round = mode ? lasting(acts) + PAUSE : ROUND
  let begun, acting = false
  animate(svg, t => {
    begun ??= mode ? t : 0
    let time = (mode === 'once' ? t - begun : (t - begun) % round) - before
    const act = time < 0 ? undefined : acts.find(([, , lasts]) => time < lasts || (time -= lasts, false))
    if (act) svg.seek(act[0] + (act[1] - act[0]) * time / act[2], t)
    else if (acting) svg.seek(acts.at(-1)[1], t)
    if (acting && !act && mode === 'once') forget(svg)
    acting = !!act
  }, () => svg.seek())
  if (!quiet()) svg.seek(mode ? acts[0][0] : acts.at(-1)[1])
  return svg
}
export function juice() {
  const svg = drawing('scene juice', '0 0 2490 724', [0, 1, 2, 3])
  animate(svg, t => svg.seek(t % LOOP), () => svg.seek())
  return svg
}
