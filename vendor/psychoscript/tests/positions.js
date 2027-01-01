// Reads random texts by position and compares with arrays of their code units. Gives what differs, or a sum over all
// answers, which is the same in Qt.
function check(seed, rounds) {
    let x = seed | 0, sum = 0;
    const rnd = n => { x = (Math.imul(x, 1103515245) + 12345) | 0; return ((x >>> 8) & 0xffff) % n; };
    const A = [0x61, 0x62, 0x7a, 0x20, 0x3c, 0x3e, 0x0a], W = [0xe9, 0x44f, 0x65e5, 0xe000, 0xfffd, 0x301];
    // ASCII, that with a few others, others with pairs, and with halves of pairs.
    const piece = (kind, n) => {
        const u = [];
        while (u.length < n) {
            const r = rnd(20);
            if (kind == 0 || r > 13 || kind == 1 && r > 0) u.push(A[rnd(A.length)]);
            else if (kind == 3 && r == 1) u.push(rnd(2) ? 0xd83d : 0xde00);
            else if (kind > 1 && r == 2) u.push(0xdbff, 0xdfff);
            else if (kind > 1 && r < 5) u.push(0xd83d, 0xde00 + rnd(4));
            else u.push(W[rnd(W.length)]);
        }
        return u;
    };
    const text = u => u.map(c => String.fromCharCode(c)).join("");
    const lead = c => c >= 0xd800 && c < 0xdc00, trail = c => c >= 0xdc00 && c < 0xe000;
    const at = (u, n, i) => { for (let k = 0; k < n.length; ++k) if (u[i + k] !== n[k]) return false; return i >= 0 && i + n.length <= u.length; };
    const find = (u, n, i) => { for (; i + n.length <= u.length; ++i) if (at(u, n, i)) return i; return -1; };
    const rfind = (u, n, i) => { for (i = Math.min(i, u.length - n.length); i >= 0; --i) if (at(u, n, i)) return i; return -1; };
    const rep = (u, w, i) => i < 0 ? text(u) : text(u.slice(0, i)) + (w.length + i + text(u.slice(i, i + 1))) + text(u.slice(i + w.length));
    const letters = c => c >= 0x61 && c <= 0x7a;
    let what = "";
    const same = (got, want, of) => {
        if (got !== want && (got === got || want === want) && !what) what = of + ": " + escape(String(got)) + " for " + escape(String(want));
        const t = String(got);
        for (let i = 0; i < t.length && i < 40; ++i) sum = (Math.imul(sum, 31) + t.charCodeAt(i)) | 0;
    };
    const pool = [];
    const put = e => { if (pool.length < 14) pool.push(e); else pool[rnd(14)] = e; };
    for (let i = 0; i < 4; ++i) { const u = piece(i, 100 + rnd(300)); put({ s: text(u), u: u }); }
    for (let round = 0; round < rounds && !what; ++round) {
        const e = pool[rnd(pool.length)], o = pool[rnd(pool.length)];
        switch (rnd(8)) {
        case 0: { const u = piece(rnd(4), rnd(400)); put({ s: text(u), u: u }); break; }
        case 1: {
            // The text so far stays what it is while a longer one goes on in the same place.
            put({ s: e.s, u: e.u });
            let s = e.s, u = e.u.slice();
            for (let i = rnd(6); i >= 0 && u.length < 3000; --i) {
                const p = piece(rnd(4), 1 + rnd(30));
                s += text(p);
                u = u.concat(p);
                same(s.length, u.length, "length of a grown one");
                same(s.charCodeAt(u.length - 1), u[u.length - 1], "end of a grown one");
            }
            e.s = s;
            e.u = u;
            break;
        }
        case 2: { const a = rnd(e.u.length + 1), b = a + rnd(300); put({ s: e.s.slice(a, b), u: e.u.slice(a, b) }); break; }
        case 3: if (e.u.length + o.u.length < 3000) put({ s: e.s + o.s, u: e.u.concat(o.u) }); break;
        }
        const s = e.s, u = e.u, n = u.length;
        same(s.length, n, "length");
        for (let k = 0; k < 6; ++k) {
            const i = rnd(n + 3), c = u[i];
            same(s.charCodeAt(i), i < n ? c : NaN, "charCodeAt");
            same(s[i], i < n ? String.fromCharCode(c) : undefined, "[]");
            same(s.charAt(i), i < n ? String.fromCharCode(c) : "", "charAt");
            same(s.codePointAt(i), i < n && lead(c) && trail(u[i + 1]) ? (c - 0xd800) * 1024 + u[i + 1] - 0xdc00 + 0x10000 : c, "codePointAt");
            const j = rnd(n + 3), a = Math.min(i, j), b = Math.max(i, j);
            same(s.slice(a, b), text(u.slice(a, b)), "slice");
            same(s.substring(b, a), text(u.slice(a, b)), "substring");
            same(s.slice(-i - 1), text(u.slice(-i - 1)), "slice from the end");
        }
        for (const i of [NaN, -1, -Infinity, Infinity, 1e10, 0.9]) {
            const k = i !== i ? 0 : Math.trunc(i), c = u[k];
            same(s.charCodeAt(i), c === undefined ? NaN : c, "charCodeAt an odd position");
            same(s.charAt(i), c === undefined ? "" : String.fromCharCode(c), "charAt an odd position");
            same(s.codePointAt(i) === undefined, c === undefined, "codePointAt an odd position");
            same(s.slice(i, 70), text(u.slice(i, 70)), "slice from an odd position");
            same(s.slice(3, i), text(u.slice(3, i)), "slice to an odd position");
            same(s.substring(i, 70), text(u.slice(Math.min(Math.max(k, 0), 70), Math.max(70, k))), "substring from an odd position");
            const j = Math.min(Math.max(k, 0), n);
            if (n) {
                same(s.indexOf("", i), j, "indexOf nothing");
                same(s.lastIndexOf("", i), i !== i ? n : j, "lastIndexOf nothing");
                same(s.includes("", i) && s.startsWith("", i) && s.endsWith("", i), true, "nothing is everywhere");
            }
        }
        const from = rnd(n + 3);
        const w = rnd(3) ? u.slice(from, from + 1 + rnd(4)) : piece(rnd(4), 1 + rnd(3));
        if (w.length && n) {
            const p = text(w), i = rnd(n + 3), k = Math.min(i, n);
            same(s.indexOf(p), find(u, w, 0), "indexOf");
            same(s.indexOf(p, i), find(u, w, k), "indexOf from");
            same(s.lastIndexOf(p), rfind(u, w, n), "lastIndexOf");
            same(s.lastIndexOf(p, i), rfind(u, w, i), "lastIndexOf from");
            same(s.includes(p, i), find(u, w, k) >= 0, "includes");
            same(s.startsWith(p), at(u, w, 0), "startsWith");
            same(s.startsWith(p, from), at(u, w, from), "startsWith from");
            same(s.endsWith(p), at(u, w, n - w.length), "endsWith");
            same(s.endsWith(p, k), at(u, w, k - w.length) && k >= w.length, "endsWith at");
            same(s.replace(p, (m, i, all) => m.length + i + all.slice(i, i + 1)), rep(u, w, find(u, w, 0)), "replace with a function");
            const parts = [];
            let start = 0;
            for (let f; (f = find(u, w, start)) >= 0; start = f + w.length) parts.push(u.slice(start, f));
            parts.push(u.slice(start));
            same(s.split(p).join("|"), parts.map(text).join("|"), "split");
        }
        let d = 0;
        while (d < n && d < o.u.length && u[d] === o.u[d]) ++d;
        same(s < o.s, d < o.u.length && (d == n || u[d] < o.u[d]), "<");
        same(s === o.s, d == n && d == o.u.length, "===");
        const units = /[a-z]+/g, twice = /(.)\1/g, wide = /[^<]/y, points = /[^]/gu;
        let i = units.lastIndex = rnd(n + 1);
        for (let k = 0; k < 5; ++k) {
            while (i < n && !letters(u[i])) ++i;
            let end = i;
            while (end < n && letters(u[end])) ++end;
            const m = units.exec(s);
            same(m ? m.index + m[0] : null, i < n ? i + text(u.slice(i, end)) : null, "exec");
            same(units.lastIndex, i < n ? end : 0, "lastIndex");
            if (!m) break;
            i = end;
        }
        i = twice.lastIndex = rnd(n + 1);
        while (i < n && (u[i] !== u[i + 1] || u[i] === 0x0a)) ++i;
        const pair = twice.exec(s);
        same(pair ? pair.index + pair[1] : null, i < n ? i + text([u[i]]) : null, "back reference");
        i = wide.lastIndex = rnd(n + 1);
        same(wide.test(s), i < n && u[i] !== 0x3c, "sticky");
        same(wide.lastIndex, i < n && u[i] !== 0x3c ? i + 1 : 0, "lastIndex of a sticky one");
        i = rnd(n + 1);
        if (i < n && !(i && trail(u[i]) && lead(u[i - 1]))) {
            points.lastIndex = i;
            const m = points.exec(s), size = lead(u[i]) && trail(u[i + 1]) ? 2 : 1;
            same(m.index + m[0], i + text(u.slice(i, i + size)), "exec of code points");
        }
        same(s.replace(/[a-z]/g, "<$&"), text([].concat(...u.map(c => letters(c) ? [0x3c, c] : [c]))), "replace");
        same(s.replace(/[^a-z]/g, (m, i, all) => all.charCodeAt(i) == m.charCodeAt(0) ? i : "?"), u.map((c, i) => letters(c) ? String.fromCharCode(c) : String(i)).join(""), "replace each with a function");
        same(s.normalize("NFC").normalize("NFD").length > 0, n > 0, "normalize");
    }
    return what || String(sum);
}
