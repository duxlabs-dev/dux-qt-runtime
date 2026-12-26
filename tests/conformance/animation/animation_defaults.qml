import QtQuick

Item {
    NumberAnimation { id: n }
    ColorAnimation { id: c }
    PropertyAnimation { id: p }
    PauseAnimation { id: wait }
    SmoothedAnimation { id: smoothAnim }
    SpringAnimation { id: springAnim }
    XAnimator { id: xa }
    Component.onCompleted: {
        console.log(n.from, n.to, n.duration, n.loops, Animation.Infinite)
        console.log(c.from, c.to, p.from, p.to, wait.duration, xa.from, xa.to, xa.duration)
        console.log(smoothAnim.velocity, smoothAnim.duration, smoothAnim.maximumEasingTime)
        console.log(springAnim.mass, springAnim.epsilon, springAnim.spring, springAnim.damping, springAnim.velocity)
        console.log(RotationAnimation.Numerical, RotationAnimation.Clockwise, RotationAnimation.Counterclockwise, RotationAnimation.Shortest)
        Qt.quit()
    }
}
