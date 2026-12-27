//! Month ranges are virtual. The default range spans over three million rows.
use dux_engine::{
    Atom, Engine, Native, Obj, Slot, Value, class,
    model::{Change, Model, Watcher, Watchers},
};
use std::{cell::Cell, rc::Rc};
class! {
    CALENDAR "Calendar",mod calendar{
        enums{
            "Month"{January=0,February=1,March=2,April=3,May=4,June=5,July=6,August=7,September=8,October=9,November=10,December=11}
        }
    }
}
class! {
    MONTHS "MonthRange":dux_engine::builtin::QT_OBJECT,mod range{
        state: |_|Rc::new(Months::default());
        props{
            FIRST "_firstMonth":Ty::Int;
            LAST "_lastMonth":Ty::Int;
            COUNT "count":Ty::Int,flag::READONLY;
        }
    }
}
#[derive(Default)]
struct Months {
    first: Cell<i32>,
    count: Cell<usize>,
    watchers: Watchers,
}
impl Model for Months {
    fn count(&self) -> usize {
        self.count.get()
    }
    fn roles(&self) -> Vec<Atom> {
        vec![Atom::new("month"), Atom::new("year")]
    }
    fn data(&self, index: usize, role: Atom) -> Value {
        if index >= self.count() {
            return Value::Undefined;
        }
        let absolute = i64::from(self.first.get()) + index as i64;
        if role == Atom::new("month") {
            (absolute.rem_euclid(12) as i32).into()
        } else if role == Atom::new("year") {
            (absolute.div_euclid(12) as i32).into()
        } else {
            Value::Undefined
        }
    }
    fn watch(&self, w: &Watcher) {
        self.watchers.add(w)
    }
}
impl Native for Months {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, range::FIRST | range::LAST) {
            self.first.set(o.num(range::FIRST) as i32);
            self.count.set((o.num(range::LAST) - o.num(range::FIRST) + 1.) as usize);
            o.set(range::COUNT, self.count());
            self.watchers.tell(&Change::Reset);
        }
    }
}
pub fn register(e: &Engine) {
    e.register("QtQuick.Controls.impl", &[], &[("MonthRange", &MONTHS)]);
    for uri in crate::MODULES {
        e.register(uri, &[], &[("Calendar", &CALENDAR)]);
        e.register_embedded(
            uri,
            "CalendarModel",
            "qrc:/controls/CalendarModel.qml",
            include_str!("../qml/CalendarModel.qml"),
        );
        for (name, abstract_name, source) in [
            ("DayOfWeekRow", "AbstractDayOfWeekRow", include_str!("../qml/DayOfWeekRow.qml")),
            ("MonthGrid", "AbstractMonthGrid", include_str!("../qml/MonthGrid.qml")),
            ("WeekNumberColumn", "AbstractWeekNumberColumn", include_str!("../qml/WeekNumberColumn.qml")),
        ] {
            e.register_embedded(
                uri,
                if uri == "QtQuick.Templates" { abstract_name } else { name },
                &format!("qrc:/controls/{name}.qml"),
                source,
            );
        }
    }
}
