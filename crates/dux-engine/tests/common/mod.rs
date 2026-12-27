use std::ops::Deref;

use dux_engine::Obj;

/// The root a test made. When the test ends, it is destroyed and its engine is shut down, so that Miri sees what leaks.
pub struct Root(pub Obj);

impl Deref for Root {
    type Target = Obj;
    fn deref(&self) -> &Obj {
        &self.0
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        self.0.destroy();
        self.0.engine().shut_down();
    }
}
