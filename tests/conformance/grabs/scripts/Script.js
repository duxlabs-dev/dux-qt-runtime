.pragma library
function mouse(button, points) {
    let s = ["press " + points[0] + " " + button];
    for (const p of points.slice(1)) s.push("move " + p);
    return s.concat(["release " + points[points.length - 1] + " " + button, "wait 450"]);
}
function touch(points) {
    let s = ["touch press 0 " + points[0], "wait 20"];
    for (const p of points.slice(1)) s.push("touch move 0 " + p, "wait 20");
    return s.concat(["touch release 0 " + points[points.length - 1], "wait 450"]);
}
function line(x0, y0, x1, y1) {
    let all = [];
    for (const t of [0, 0.1, 0.2, 0.35, 0.5, 0.75, 1]) all.push(Math.round(x0 + (x1 - x0) * t) + " " + Math.round(y0 + (y1 - y0) * t));
    return all;
}
function both(points) { return mouse("left", points).concat(touch(points)); }

let seen = null;
function name(o) {
    return o === null ? "null" : String(o).replace(/_QMLTYPE.*|\(.*/, "").replace("QQuick", "");
}
function watch(d) {
    if (seen)
        return;
    seen = d;
    d.grabChanged.connect((g, t, e, p) => console.log("DEV", name(g), t));
}
