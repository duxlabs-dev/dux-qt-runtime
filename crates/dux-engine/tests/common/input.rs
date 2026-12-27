use std::sync::Arc;

use dux_engine::{Error, Source};
use dux_qml::unit::Unit;

pub struct Input(pub Arc<Unit>);

impl Source for Input {
    fn unit(&self, _: &str) -> Result<Arc<Unit>, Vec<Error>> {
        Ok(self.0.clone())
    }
}
