function f(n) { return Math.round(n * 1000) / 1000 + 0 }
function q(p) { return f(p.x) + "," + f(p.y) }
function e(n, p) { console.log(n, p.pointCount, "c", q(p.center), q(p.startCenter), q(p.previousCenter), "s", f(p.scale), f(p.previousScale), "a", f(p.angle), f(p.previousAngle), f(p.rotation), "p", q(p.point1), q(p.point2), q(p.startPoint1), q(p.startPoint2), p.accepted, "active", a.pinch.active, "t", b.x, b.y, f(b.scale), f(b.rotation)) }
