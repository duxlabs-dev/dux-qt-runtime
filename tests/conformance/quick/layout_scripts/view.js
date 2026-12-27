function report(view) {
    view.forceLayout()
    console.log(view.contentX, view.contentY, view.contentWidth, view.contentHeight, view.originX, view.originY)
    console.log(view.currentIndex, view.indexAt(view.contentX + 1, view.contentY + 1), view.atYBeginning, view.atYEnd)
    let created = [], inView = []
    for (let i = 0; i < view.count; ++i) {
        let child = view.itemAtIndex(i)
        if (!child) continue
        created.push(i)
        let p = child.mapToItem(view, 0, 0)
        if (child.visible && p.y < view.height && p.y + child.height > 0
                && p.x < view.width && p.x + child.width > 0)
            inView.push(i)
    }
    console.log(created, inView)
}
