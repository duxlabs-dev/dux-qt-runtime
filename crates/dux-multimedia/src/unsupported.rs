//! Keep imports and error handling available on hosts without a player.
use super::{
    audio::Clip,
    output::Device,
    session::{Info, Tick},
};
pub fn devices() -> (Vec<Device>, bool) {
    (vec![], false)
}
pub fn when_devices_change(_: impl FnOnce() + Send + 'static) -> u64 {
    0
}
pub fn forget(_: u64) {}
pub fn warm_up<T>(_: impl FnOnce() -> (Takes, T)) {}
pub struct Picture(pub dux_scene::Pixels);
pub struct Refused;
impl Picture {
    pub fn refused(&self) -> Refused {
        Refused
    }
}
#[derive(Default)]
pub struct Takes;
impl Takes {
    pub fn of(_: &dyn dux_scene::VideoSurface) -> Self {
        Self
    }
}
pub struct Stream {
    pub info: Info,
    never: std::convert::Infallible,
}
impl Stream {
    pub fn open(_: &str, _: Option<&str>, _: Takes) -> Result<Self, String> {
        Err("No system media backend on this platform".into())
    }
    pub fn clip(_: &Clip, _: &str) -> Result<Self, String> {
        Self::open("", None, Takes)
    }
    pub fn play(&self, _: bool) -> Result<(), String> {
        match self.never {}
    }
    pub fn tick(&mut self) -> Result<Tick, String> {
        match self.never {}
    }
    pub fn plain(&mut self, _: Refused, _: Takes) -> Result<i64, String> {
        match self.never {}
    }
    pub fn seek(&mut self, _: i64, _: f64) {
        match self.never {}
    }
    pub fn volume(&self, _: f64) {
        match self.never {}
    }
    pub fn device(&self, _: &str) {
        match self.never {}
    }
    pub fn loops(&mut self, _: i32) {
        match self.never {}
    }
    pub fn track(&self, _: usize, _: i32) {
        match self.never {}
    }
}
