use std::collections::{HashMap, HashSet};

use dux_quick::{access::role, focus};
use dux_scene::{AccessAction as Request, AccessNode, AccessRange, AccessTree, Affine, Rect};
use rune::rune_a11y::{
    Action, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, Toggled, TreeId, TreeUpdate,
    long_text::long_text_selection,
};

use super::*;

fn role_of(role: Role) -> u32 {
    match role {
        Role::Button | Role::DefaultButton => role::BUTTON,
        Role::Link => role::LINK,
        Role::CheckBox => role::CHECK_BOX,
        Role::Switch => role::SWITCH,
        Role::RadioButton => role::RADIO_BUTTON,
        Role::Label => role::STATIC_TEXT,
        Role::Heading => 0x414,
        Role::Paragraph => 0x83,
        Role::Note => 0x41b,
        Role::TextInput
        | Role::SearchInput
        | Role::MultilineTextInput
        | Role::PasswordInput
        | Role::EmailInput
        | Role::UrlInput
        | Role::PhoneNumberInput
        | Role::NumberInput => role::EDITABLE_TEXT,
        Role::Slider => role::SLIDER,
        Role::SpinButton => role::SPIN_BOX,
        Role::ProgressIndicator | Role::Meter => role::PROGRESS_BAR,
        Role::Tab => role::PAGE_TAB,
        Role::TabList => role::PAGE_TAB_LIST,
        Role::TabPanel => 0x26,
        Role::Menu => role::POPUP_MENU,
        Role::MenuBar => role::MENU_BAR,
        Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio => role::MENU_ITEM,
        Role::Dialog | Role::AlertDialog => role::DIALOG,
        Role::Alert => 0x08,
        Role::Image => 0x28,
        Role::List | Role::ListBox => 0x21,
        Role::ListItem | Role::ListBoxOption => role::LIST_ITEM,
        Role::ComboBox | Role::EditableComboBox => role::COMBO_BOX,
        Role::ScrollBar => role::SCROLL_BAR,
        Role::ScrollView | Role::Pane => role::PANE,
        Role::Table => 0x18,
        Role::ColumnHeader => 0x19,
        Role::RowHeader => 0x1a,
        Role::Row => 0x1c,
        Role::Cell => 0x1d,
        Role::Tree => 0x23,
        Role::TreeItem => 0x24,
        Role::Splitter => role::SEPARATOR,
        Role::Status => 0x17,
        Role::Toolbar => role::TOOL_BAR,
        Role::Tooltip => role::TOOL_TIP,
        Role::Group => role::GROUPING,
        _ => role::CLIENT,
    }
}

const ACTIONS: [(Action, Request); 10] = [
    (Action::Click, Request::Press),
    (Action::Focus, Request::Focus),
    (Action::Increment, Request::Increase),
    (Action::Decrement, Request::Decrease),
    (Action::ScrollIntoView, Request::Show),
    (Action::ScrollUp, Request::ScrollUp),
    (Action::ScrollDown, Request::ScrollDown),
    (Action::ScrollLeft, Request::ScrollLeft),
    (Action::ScrollRight, Request::ScrollRight),
    (Action::SetValue, Request::SetValue(String::new())),
];

fn offset(nodes: &HashMap<NodeId, Node>, id: NodeId, at: TextPosition) -> Option<usize> {
    if at.node == id {
        return Some(at.character_index);
    }
    let mut start = 0;
    for child in nodes.get(&id)?.children() {
        let run = nodes.get(child)?;
        if *child == at.node {
            return Some(
                start + run.character_lengths().iter().take(at.character_index).map(|&v| v as usize).sum::<usize>(),
            );
        }
        if run.role() == Role::TextRun {
            start += run.value().unwrap_or_default().len();
        }
    }
    None
}

fn describe(nodes: &HashMap<NodeId, Node>, id: NodeId, n: &Node) -> AccessNode {
    let role = role_of(n.role());
    let password = n.role() == Role::PasswordInput;
    let value = if password { "" } else { n.value().unwrap_or_default() };
    let text_selection = n.text_selection().filter(|_| !password).and_then(|s| {
        let at = |p| offset(nodes, id, p).filter(|&i| value.is_char_boundary(i));
        Some((at(s.anchor)?, at(s.focus)?))
    });
    let mut actions = Vec::new();
    for (action, request) in ACTIONS {
        if n.supports_action(action) {
            actions.push(request);
        }
    }
    let range = n.numeric_value().map(|value| AccessRange {
        value: Some(value),
        min: n.min_numeric_value(),
        max: n.max_numeric_value(),
        step: n.numeric_value_step(),
    });
    AccessNode {
        id: id.0,
        role,
        name: n.label().unwrap_or_default().into(),
        value: value.into(),
        description: n.description().unwrap_or_default().into(),
        identifier: n.author_id().unwrap_or_default().into(),
        labelled_by: n.labelled_by().first().map(|id| id.0),
        enabled: !n.is_disabled(),
        focusable: n.supports_action(Action::Focus),
        checkable: n.toggled().is_some(),
        checked: n.toggled() == Some(Toggled::True),
        mixed: n.toggled() == Some(Toggled::Mixed),
        selectable: n.is_selected().is_some(),
        selected: n.is_selected().unwrap_or_default(),
        expanded: n.is_expanded(),
        editable: (role == role::EDITABLE_TEXT || n.role() == Role::EditableComboBox) && !n.is_read_only(),
        read_only: n.is_read_only(),
        multi_line: n.is_multiline(),
        password,
        search: n.role() == Role::SearchInput,
        selectable_text: n.supports_action(Action::SetTextSelection),
        text_selection,
        default_button: n.role() == Role::DefaultButton,
        modal: n.is_modal(),
        actions,
        range,
        ..Default::default()
    }
}

fn takes_name_from_content(n: &Node) -> bool {
    let named = matches!(
        n.role(),
        Role::Button
            | Role::DefaultButton
            | Role::CheckBox
            | Role::RadioButton
            | Role::Link
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
    );
    named && n.label().is_none() && n.labelled_by().is_empty()
}

fn caption<'a>(nodes: &'a HashMap<NodeId, Node>, n: &Node, out: &mut Vec<(NodeId, &'a str)>) {
    for id in n.children() {
        let Some(child) = nodes.get(id).filter(|c| !c.is_hidden()) else { continue };
        match child.role() {
            Role::Label => out.extend(child.value().map(|text| (*id, text))),
            Role::Image => out.extend(child.label().map(|text| (*id, text))),
            Role::GenericContainer => caption(nodes, child, out),
            _ => {}
        }
    }
}

fn holds_links(nodes: &HashMap<NodeId, Node>, id: NodeId) -> bool {
    nodes[&id].children().iter().filter_map(|c| nodes.get(c)).any(|c| c.role() != Role::TextRun)
}

pub(super) fn subtree(update: TreeUpdate) -> Option<AccessTree> {
    let root = update.tree?.root;
    let nodes: HashMap<_, _> = update.nodes.into_iter().collect();
    let mut out = AccessTree::default();
    // macOS accepts a press on a button's text and drops it, and clients find that text before the button.
    let mut captions = HashSet::new();
    let mut stack = vec![(root, None, Affine::IDENTITY)];
    while let Some((id, mut parent, mut map)) = stack.pop() {
        let Some(n) = nodes.get(&id) else { continue };
        if n.is_hidden() || n.role() == Role::TextRun || captions.contains(&id) {
            continue;
        }
        // The window applies the root's device scale (rune-runtime-a11y/src/a11y/tree.rs).
        if id != root {
            if let Some(transform) = n.transform() {
                map = map.then_inner(Affine(transform.as_coeffs()));
            }
            let mut node = describe(&nodes, id, n);
            if takes_name_from_content(n) {
                let mut parts = Vec::new();
                caption(&nodes, n, &mut parts);
                node.name = parts.iter().map(|(_, text)| *text).collect::<Vec<_>>().join(" ");
                captions.extend(parts.into_iter().map(|(id, _)| id).filter(|id| !holds_links(&nodes, *id)));
            }
            node.parent = parent;
            node.focused = id == update.focus;
            if node.focused {
                out.focus = Some(id.0);
            }
            if let Some(r) = n.bounds() {
                node.rect = map.map_rect(Rect::new(r.x0, r.y0, r.width(), r.height()));
            }
            parent = Some(id.0);
            out.nodes.push(node);
        }
        stack.extend(n.children().iter().rev().map(|&child| (child, parent, map)));
    }
    Some(out)
}

fn request(node: NodeId, action: &Request, numeric: bool) -> Option<ActionRequest> {
    let (action, data) = match action {
        Request::SetValue(v) if numeric => (Action::SetValue, Some(ActionData::NumericValue(v.parse().ok()?))),
        Request::SetValue(v) => (Action::SetValue, Some(ActionData::Value(v.as_str().into()))),
        Request::Select(a, b) => {
            let span = long_text_selection(node, *a, *b);
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(span)))
        }
        Request::Toggle => (Action::Click, None),
        _ => (ACTIONS.into_iter().find(|(_, a)| a == action)?.0, None),
    };
    Some(ActionRequest { target_node: node, target_tree: TreeId::ROOT, action, data })
}

impl<S: View> Mount<S> {
    pub(super) fn capture_access(&self) {
        let tree = self.tree.borrow();
        self.access.replace(tree.as_ref().and_then(|t| subtree(t.core().accessibility_tree())).map(Box::new));
    }

    pub(super) fn accessibility(&self, o: &Obj) -> Option<AccessTree> {
        if self.dispatching.get() {
            return self.access.borrow().as_deref().cloned();
        }
        if !S::SNAPSHOT && !S::SNAPSHOT_BUTTON {
            return subtree(self.tree.borrow().as_ref()?.core().accessibility_tree());
        }
        if self.tree.borrow().is_none() {
            if let Some(tree) = self.access.borrow().as_deref() {
                return Some(tree.clone());
            }
            let scene = scene::of(o)?;
            if self.is_still() {
                let tree = self.still_access(o, scene.scale())?;
                self.access.replace(Some(Box::new(tree.clone())));
                return Some(tree);
            }
            self.create_tree(o);
            let r = item::local_rect(o);
            self.step(o, clock::now(o.engine()), Size::new(r.w, r.h), scene.scale())?;
            self.capture_access();
            self.tree.take();
        } else {
            self.capture_access();
        }
        self.access.borrow().as_deref().cloned()
    }

    pub(super) fn act(&self, o: &Obj, local: u64, action: &Request) {
        self.wake_button(o);
        let queued = self
            .with_tree(o, |tree| {
                let numeric = matches!(action, Request::SetValue(_))
                    && tree
                        .core()
                        .accessibility_tree()
                        .nodes
                        .iter()
                        .any(|(id, n)| id.0 == local && n.numeric_value().is_some());
                let Some(req) = request(NodeId(local), action, numeric) else { return false };
                tree.dispatch(|rt, _| rt.a11y_action(&req))
            })
            .unwrap_or_default();
        if !queued {
            return;
        }
        if matches!(action, Request::Focus) {
            focus::force(o, focus::OTHER);
        }
        self.advance(o);
        if !o.is_ending() && self.tree.borrow().as_ref().is_some_and(|t| t.core().has_focus()) {
            focus::force(o, focus::OTHER);
        }
    }
}
