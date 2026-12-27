use dux_scene::{Point, ScrollPhase};

/// Qt tells the axes of a slanted turn apart: once both went out, an empty event follows, unless an update was taken.
pub fn deliver(
    phase: ScrollPhase,
    angle: Point,
    pixels: Option<Point>,
    mut send: impl FnMut(Point, Option<Point>) -> bool,
) {
    let taken = send(angle, pixels);
    if angle.x == 0.0 || angle.y == 0.0 || phase == ScrollPhase::Update && taken {
        return;
    }
    send(Point::default(), pixels.map(|_| Point::default()));
}

#[test]
fn a_diagonal_wheel_turn_has_an_empty_second_event_unless_an_update_was_taken() {
    let turn = Point::new(60., -120.);
    let pixels = Some(Point::new(2., -4.));
    let empty = (Point::default(), Some(Point::default()));
    let events = |phase, angle, taken| {
        let mut events = Vec::new();
        deliver(phase, angle, pixels, |a, p| {
            events.push((a, p));
            taken
        });
        events
    };
    assert_eq!(events(ScrollPhase::Update, turn, false), [(turn, pixels), empty]);
    assert_eq!(events(ScrollPhase::Update, turn, true), [(turn, pixels)]);
    assert_eq!(events(ScrollPhase::None, turn, true), [(turn, pixels), empty]);
    for straight in [Point::new(0., 120.), Point::new(-120., 0.)] {
        assert_eq!(events(ScrollPhase::Update, straight, false), [(straight, pixels)]);
    }
}
