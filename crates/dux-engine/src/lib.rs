//! The QML engine: objects with properties, bindings and signals, made from compiled documents, and their life in
//! JavaScript. It knows nothing of items, windows or drawing.

mod alike;
pub mod atom;
pub mod bind;
pub mod binding;
mod body;
pub mod builtin;
#[cfg(feature = "census")]
pub mod census;
pub mod coerce;
pub mod color;
pub mod context;
pub mod create;
pub mod date;
#[cfg(feature = "test-delays")]
pub mod delays;
#[cfg(feature = "delegate-profile")]
pub mod delegate_profile;
pub mod engine;
pub mod error;
mod expr;
pub mod incubate;
pub mod js;
pub mod link;
pub mod link_ahead;
pub mod model;
pub mod models;
pub mod object;
#[cfg(feature = "profile-qml")]
mod profile;
mod tidy;
pub mod types;
pub mod value;
pub mod valuetype;

pub use atom::Atom;
pub use create::{CustomValue, Making, Recipe};
pub use engine::{Engine, Source, WeakEngine};
pub use error::Error;
pub use incubate::{Incubator, Mode};
pub use object::{Ending, Handler, Obj, WeakObj};
pub use tidy::Tidy;
pub use types::{Class, Def, Ends, Interceptor, Kind, Member, Native, SigId, Slot, Ty, Type, flag};
pub use value::{Items, Late, ObjList, Ready, Value, lists_changed};
mod civil;
pub use civil::iso;
pub mod console;
mod font_string;
pub mod locale;
pub mod qt_api;
mod qt_enums;
pub mod qt_values;
mod signature;
pub mod strings;
pub mod suspend;
mod texts;
mod url_text;
mod value_methods;
pub mod worker;
pub mod xhr;
pub use font_string::{Font, part};
pub use url_text::path_text;

/// Makes ahead what an engine needs of its thread. The first use of each thread-local value that has a destructor takes
/// the lock that the dynamic loader holds while another thread loads a library, such as a graphics driver.
pub fn ready_thread() {
    psychoscript::ready_thread();
    civil::refresh();
    // The table of names, and the shared values that properties start with.
    Atom::new("");
    // Register the defaults table destructor before the graphics driver takes the loader lock.
    types::ready_defaults();
    signature::ready();
    for ty in [Ty::String, Ty::Matrix, Ty::Easing, Ty::Array, Ty::Font] {
        types::initial(&types::PropTy::Native(ty), Def::Zero);
    }
}
