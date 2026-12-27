function report(group, a, b, c) {
    group.forceLayout()
    console.log(group.implicitWidth, group.implicitHeight, a.x, a.y, b.x, b.y, c.x, c.y)
    b.visible = !b.visible
    a.width = 23
    group.forceLayout()
    console.log(group.implicitWidth, group.implicitHeight, c.x, c.y)
}
