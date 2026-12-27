.pragma library

const corners = { s: 4, m: 8 };
const step = 4;
var calls = 0;
var label = "first";

function half(width, height) {
    return Math.max(0, Math.min(width, height)) / 2;
}

function round(width, height, scale = 1) {
    const h = half(width, height);
    return h * Math.min(1, scale);
}

function corner(name) {
    return corners[name] || corners.m;
}

function stepped(size) {
    return Math.max(16, Math.ceil(size / step) * step);
}

function scales(url) {
    const text = String(url || "");
    if (text.startsWith("image:"))
        return true;
    const path = text.replace(/[?#].*$/, "");
    return path.endsWith("svg") || path.endsWith("pdf");
}

function load(url, size, ratio) {
    return scales(url) ? size : size * Math.max(1, ratio || 1);
}

function parse(value) {
    const text = String(value || "");
    if (text.startsWith("svg:"))
        return { kind: "svg", source: text.substring(4), corner: "" };
    return { kind: text ? "name" : "", name: text };
}

function count() { calls++; return calls; }
function counted() { return "calls " + calls + " " + label; }
function relabel(text) { label = text; return label; }

function factorial(n) { return n <= 1 ? 1 : n * factorial(n - 1); }
function even(n) { return n === 0 ? true : odd(n - 1); }
function odd(n) { return n === 0 ? false : even(n - 1); }

function strings(v) { return String(v); }
function kind(v) { return typeof v + " " + String(v); }

function broken(v) { return v.missing.part; }
function outer(v) { const a = half(4, 2); return a + broken(v); }
function guarded(v) { try { return outer(v); } catch (e) { return e.name + ": " + e.message; } }
function trail(v) { return stackOf(v, 1); }
function stackOf(v) {
    const e = new Error("here");
    return e.stack;
}
function unknown() { return nowhere + 1; }

function answer() { return 1; }
function ask() { return answer() * 10; }
var changed = function () { return 5; };
function useChanged() { return changed(); }

function own() { return typeof this; }
function first() { return arguments.length; }
function name(item) { return item.objectName + "/" + item.width; }
function set(item, w) { item.width = w; return item.width; }
function twice(f, v) { return f(f(v)); }
function local(round) { const corner = round + 1; return corner; }
