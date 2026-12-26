function f(n) { return Math.round(n * 100) / 100 + 0 }
function q(p) { return f(p.x) + "," + f(p.y) }
function report() {
    console.log("now", p.active, "box", f(b.scale), f(b.rotation), q(b), "scale", f(p.scale), f(p.activeScale), f(p.persistentScale), f(p.scaleAxis.activeValue),
        "rot", f(p.rotation), f(p.persistentRotation), "tr", q(p.translation), q(p.activeTranslation), q(p.persistentTranslation), f(p.xAxis.activeValue))
}
