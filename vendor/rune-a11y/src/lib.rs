//! Rune's accessibility tree, text navigation, and its bridges for AT-SPI2 on Linux and NSAccessibility on macOS.
#![cfg_attr(not(target_os = "macos"), forbid(unsafe_code))]
#![deny(unsafe_code)]

// Ignore closed-pipe stderr errors (EPIPE / ERROR_NO_DATA) so runtime diagnostics never panic.
#[allow(unused_macros)]
macro_rules! eprintln {
    ($($arg:tt)*) => { ::rune_core::eprintln_lossy!($($arg)*) };
}

mod filter;
mod geometry;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod long_text;
#[cfg(target_os = "macos")]
pub mod macos;
mod model;
mod roles;
#[cfg(any(test, target_os = "macos"))]
pub(crate) mod shortcut;
pub mod text;
mod tree;
pub use filter::FilterResult;
pub use filter::common_filter;
pub use filter::common_filter_with_root_exception;
pub use geometry::Affine;
pub use geometry::Point;
pub use geometry::Rect;
pub use geometry::Size;
pub use geometry::Vec2;
pub use model::ActionMask;
pub use model::Node;
pub use model::NodeFlags;
pub use model::NodeId;
pub use model::Tree;
pub use model::TreeId;
pub use model::TreeInfo;
pub use model::TreeUpdate;
pub use model::UpdateKind;
pub use roles::Action;
pub use roles::ActionData;
pub use roles::ActionHandler;
pub use roles::ActionRequest;
pub use roles::ActivationHandler;
pub use roles::AriaCurrent;
pub use roles::AutoComplete;
pub use roles::CustomAction;
pub use roles::DeactivationHandler;
pub use roles::HasPopup;
pub use roles::Invalid;
pub use roles::ListStyle;
pub use roles::Live;
pub use roles::Orientation;
pub use roles::Role;
pub use roles::ScrollHint;
pub use roles::ScrollUnit;
pub use roles::SortDirection;
pub use roles::TextDirection;
pub use roles::TextEdit;
pub use roles::TextPosition;
pub use roles::TextSelection;
pub use roles::Toggled;
pub use tree::A11yTree;
pub use tree::BridgeChangeHandler;
pub use tree::ChangeFlags;
pub use tree::DetachMode;
pub use tree::NoopChangeHandler;
pub use tree::NodeEntry;
pub use tree::NodeRef;
pub use tree::SharedA11yTree;
pub use tree::TreeTx;
pub use tree::UpsertOutcome;