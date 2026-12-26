//! Models and what makes delegates from them.

pub mod access;
pub mod chooser;
pub mod delegate_model;
pub mod delegates;
mod filters;
pub mod index;
pub mod instantiator;
pub mod item_model;
pub(crate) mod list_copy;
pub mod list_model;
pub mod object_model;
pub mod package;
pub mod sort_filter;
mod sorters;

use crate::engine::Engine;

pub(crate) fn register(e: &Engine) {
    e.register(
        "QtQml.Models",
        &[],
        &[
            ("DelegateChoice", &chooser::DELEGATE_CHOICE),
            ("DelegateChooser", &chooser::DELEGATE_CHOOSER),
            ("DelegateModel", &delegate_model::DELEGATE_MODEL),
            ("DelegateModelGroup", &delegate_model::DELEGATE_MODEL_GROUP),
            ("Instantiator", &instantiator::INSTANTIATOR),
            ("ListModel", &list_model::LIST_MODEL),
            ("ListElement", &list_model::LIST_ELEMENT),
            ("ObjectModel", &object_model::OBJECT_MODEL),
            ("Package", &package::PACKAGE),
        ],
    );
    sort_filter::register(e);
}
