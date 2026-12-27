//! `Accessible` data as Rune's accessibility bridges take it.

use std::collections::HashMap;

use dux_scene::{AccessAction, AccessNode, AccessTree, WindowEvent};
use rune_a11y::long_text::{LINE_CLASS, LINES_BOX_CLASS, long_text_selection};
use rune_a11y::{
    Action, ActionData, ActionRequest, CustomAction, Live, Node, NodeId, Rect, Role, Toggled, TreeId, TreeInfo,
    TreeUpdate, UpdateKind,
};

/// AT-SPI has no word for one, and Qt says this. Rune would say the largest numbers there are.
const UNKNOWN_LIMIT: Option<f64> = if cfg!(target_os = "linux") { Some(0.0) } else { None };

/// What AT-SPI only has by name.
const NAMED: [(AccessAction, &str); 9] = [
    (AccessAction::Focus, "Set Focus"),
    (AccessAction::Increase, "Increase"),
    (AccessAction::Decrease, "Decrease"),
    (AccessAction::ScrollUp, "Scroll Up"),
    (AccessAction::ScrollDown, "Scroll Down"),
    (AccessAction::ScrollLeft, "Scroll Left"),
    (AccessAction::ScrollRight, "Scroll Right"),
    (AccessAction::PreviousPage, "Previous Page"),
    (AccessAction::NextPage, "Next Page"),
];

/// What a request of assistive technology asks of `tree`.
pub(crate) fn asked(r: ActionRequest, tree: &AccessTree) -> Option<WindowEvent> {
    let node = r.target_node.0;
    let has = |a: AccessAction| tree.nodes.iter().any(|n| n.id == node && n.actions.contains(&a));
    let action = match (r.action, r.data) {
        (_, Some(ActionData::Edit(edit))) => {
            use dux_scene::AccessEdit;
            use rune_a11y::TextEdit;
            AccessAction::Edit(match edit {
                TextEdit::Insert(at, text) => AccessEdit::Insert(at, text.into()),
                TextEdit::Copy(a, b) => AccessEdit::Copy(a, b),
                TextEdit::Cut(a, b) => AccessEdit::Cut(a, b),
                TextEdit::Delete(a, b) => AccessEdit::Delete(a, b),
                TextEdit::Paste(at) => AccessEdit::Paste(at),
                TextEdit::Replace(text) => AccessEdit::Replace(text.into()),
            })
        }
        (Action::Click | Action::Expand | Action::Collapse, _) => {
            let toggle = has(AccessAction::Toggle) && !has(AccessAction::Press);
            if toggle { AccessAction::Toggle } else { AccessAction::Press }
        }
        (Action::Focus, _) => AccessAction::Focus,
        (Action::Increment, _) => AccessAction::Increase,
        (Action::Decrement, _) => AccessAction::Decrease,
        // VoiceOver scrolls by pages.
        (Action::ScrollUp, _) if has(AccessAction::PreviousPage) => AccessAction::PreviousPage,
        (Action::ScrollDown, _) if has(AccessAction::NextPage) => AccessAction::NextPage,
        (Action::ScrollUp, _) => AccessAction::ScrollUp,
        (Action::ScrollDown, _) => AccessAction::ScrollDown,
        (Action::ScrollLeft, _) => AccessAction::ScrollLeft,
        (Action::ScrollRight, _) => AccessAction::ScrollRight,
        (Action::ScrollIntoView, _) => AccessAction::Show,
        (Action::SetValue, Some(ActionData::Value(v))) => AccessAction::SetValue(v.into()),
        (Action::ReplaceSelectedText, Some(ActionData::Value(v))) => {
            AccessAction::Edit(dux_scene::AccessEdit::Replace(v.into()))
        }
        (Action::SetValue, Some(ActionData::NumericValue(v))) => AccessAction::SetValue(v.to_string()),
        (Action::CustomAction, Some(ActionData::CustomAction(at))) => NAMED.get(usize::try_from(at).ok()?)?.0.clone(),
        (Action::SetTextSelection, Some(ActionData::SetTextSelection(to))) => {
            AccessAction::Select(to.anchor.character_index, to.focus.character_index)
        }
        _ => return None,
    };
    Some(WindowEvent::AccessAction { node, action })
}

/// The focus, if it is in the tree: one that isn't would be a panic.
pub(crate) fn focus(tree: &AccessTree) -> Option<u64> {
    tree.focus.filter(|f| tree.nodes.iter().any(|n| n.id == *f))
}

/// The whole tree as Rune takes it. `window` has the title that the root goes by, where the desktop wants a window there.
pub(crate) fn update(tree: &AccessTree, scale: f64, window: Option<&str>) -> TreeUpdate {
    let mut children: HashMap<u64, Vec<NodeId>> = HashMap::new();
    for n in &tree.nodes {
        if let Some(p) = n.parent {
            children.entry(p).or_default().push(NodeId(n.id));
        }
    }
    let mut nodes: Vec<_> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut out = node(n, scale);
            if i == 0 {
                root_of(&mut out, window);
            } else {
                out.add_action(Action::ScrollIntoView);
            }
            let mut within = children.remove(&n.id).unwrap_or_default();
            if !n.lines.is_empty() {
                within.push(line_id(n, 0));
            }
            out.set_children(within);
            (NodeId(n.id), out)
        })
        .collect();
    nodes.extend(tree.nodes.iter().filter(|n| !n.lines.is_empty()).flat_map(|n| lines(n, scale)));
    if nodes.is_empty() {
        let mut out = Node::new(Role::GenericContainer);
        root_of(&mut out, window);
        nodes.push((NodeId(0), out));
    }
    let root = nodes[0].0;
    if let Some(a) = &tree.announcement {
        // Rune says the label of a live node that is new.
        let mut said = Node::new(Role::Label);
        said.set_label(a.message.as_str());
        said.set_value(a.message.as_str());
        said.set_live(if a.assertive { Live::Assertive } else { Live::Polite });
        let children: Vec<_> = nodes[0].1.children().iter().copied().chain([NodeId(a.id)]).collect();
        nodes[0].1.set_children(children);
        nodes.push((NodeId(a.id), said));
    }
    let focus = focus(tree).map_or(root, NodeId);
    TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus, kind: UpdateKind::Full }
}

/// Apart from those of the tree, which count up from one.
fn line_id(n: &AccessNode, at: usize) -> NodeId {
    NodeId(1 << 63 | n.id << 16 | at.min(0xffff) as u64)
}

/// A field's lines the way `rune_a11y::long_text` looks for them: in a box, by names that nothing else has.
fn lines(n: &AccessNode, scale: f64) -> Vec<(NodeId, Node)> {
    let shown = &n.lines[..n.lines.len().min(0xffff)];
    let mut all = vec![Node::new(Role::GenericContainer)];
    all[0].set_class_name(LINES_BOX_CLASS);
    all[0].set_author_id("0:0");
    all[0].set_children((1..=shown.len()).map(|at| line_id(n, at)).collect::<Vec<_>>());
    for l in shown {
        let mut line = Node::new(Role::GenericContainer);
        line.set_class_name(LINE_CLASS);
        line.set_author_id(format!("{}:{}", l.range.start, l.range.end));
        line.set_bounds(bounds(l.rect, scale));
        let edge = |x: f32| (f64::from(x) * scale) as f32;
        line.set_character_lengths(l.letters.iter().map(|l| l.0).collect::<Vec<_>>());
        line.set_character_positions(l.letters.iter().map(|l| edge(l.1)).collect::<Vec<_>>());
        line.set_character_widths(l.letters.iter().map(|l| edge(l.2)).collect::<Vec<_>>());
        all.push(line);
    }
    all.into_iter().enumerate().map(|(at, node)| (line_id(n, at), node)).collect()
}

fn bounds(r: dux_scene::Rect, scale: f64) -> Rect {
    Rect::new(r.x * scale, r.y * scale, r.right() * scale, r.bottom() * scale)
}

fn root_of(out: &mut Node, window: Option<&str>) {
    // Without a window of its own, its elements are the real window's.
    out.set_role(if window.is_some() { Role::Window } else { Role::GenericContainer });
    if let Some(title) = window {
        out.set_label(title);
    }
}

fn node(n: &AccessNode, scale: f64) -> Node {
    let mut out = Node::new(role(n));
    // A text says its name as its value.
    let text = out.role() == Role::Label;
    if !n.name.is_empty() && !text {
        out.set_label(n.name.as_str());
    }
    if text && n.value.is_empty() {
        out.set_value(n.name.as_str());
    } else if !n.value.is_empty() {
        out.set_value(n.value.as_str());
    }
    if !n.description.is_empty() {
        out.set_description(n.description.as_str());
    }
    out.set_bounds(bounds(n.rect, scale));
    if !n.enabled {
        out.set_disabled();
    }
    if n.read_only {
        out.set_read_only();
    }
    if n.checkable && out.role() == Role::Tab {
        out.set_selected(n.checked);
    } else if n.checkable {
        out.set_toggled(match n.checked {
            _ if n.mixed => Toggled::Mixed,
            true => Toggled::True,
            false => Toggled::False,
        });
    }
    if n.selected || n.selectable {
        out.set_selected(n.selected);
    }
    if n.modal {
        out.set_modal();
    }
    if n.multi_line {
        out.set_multiline();
    }
    if !n.identifier.is_empty() {
        out.set_author_id(n.identifier.as_str());
    }
    if let Some((anchor, caret)) = n.text_selection {
        out.set_text_selection(long_text_selection(NodeId(n.id), anchor, caret));
        out.add_action(Action::SetTextSelection);
        let set = n.actions.iter().any(|a| matches!(a, AccessAction::SetValue(_) | AccessAction::Edit(_)));
        if set && n.enabled && !n.read_only && !n.password {
            out.add_action(Action::ReplaceSelectedText);
        }
    }
    if let Some(by) = n.labelled_by {
        out.set_labelled_by(vec![NodeId(by)]);
    }
    if let Some(open) = n.expanded {
        out.set_expanded(open);
        out.add_action(if open { Action::Collapse } else { Action::Expand });
    }
    if let Some(r) = n.range {
        for (value, set) in [
            (r.value, Node::set_numeric_value as fn(&mut Node, f64)),
            (r.min.or(UNKNOWN_LIMIT), Node::set_min_numeric_value),
            (r.max.or(UNKNOWN_LIMIT), Node::set_max_numeric_value),
            (r.step, Node::set_numeric_value_step),
        ] {
            if let Some(v) = value {
                set(&mut out, v);
            }
        }
    }
    if n.focusable {
        out.add_action(Action::Focus);
    }
    for a in &n.actions {
        out.add_action(match a {
            AccessAction::Press | AccessAction::Toggle => Action::Click,
            AccessAction::Increase => Action::Increment,
            AccessAction::Decrease => Action::Decrement,
            AccessAction::Focus => Action::Focus,
            AccessAction::Show => Action::ScrollIntoView,
            AccessAction::ScrollUp | AccessAction::PreviousPage => Action::ScrollUp,
            AccessAction::ScrollDown | AccessAction::NextPage => Action::ScrollDown,
            AccessAction::ScrollLeft => Action::ScrollLeft,
            AccessAction::ScrollRight => Action::ScrollRight,
            AccessAction::SetValue(_) | AccessAction::Edit(_) => Action::SetValue,
            AccessAction::Select(..) => Action::SetTextSelection,
        });
    }
    if cfg!(target_os = "linux") {
        let named = NAMED.iter().zip(0..).filter(|((a, _), _)| n.actions.contains(a));
        let named: Vec<_> = named.map(|((_, name), id)| CustomAction { id, description: (*name).into() }).collect();
        if !named.is_empty() {
            out.add_action(Action::CustomAction);
            out.set_custom_actions(named);
        }
    }
    out
}

fn is_choice(n: &AccessNode) -> bool {
    !n.name.is_empty() && (n.selectable || n.actions.contains(&AccessAction::Press))
}

/// From the numbers of `Accessible.Role`.
fn role(n: &AccessNode) -> Role {
    match n.role {
        0x01 | 0x10 | 0x80 => Role::Pane,
        0x02 => Role::MenuBar,
        0x03 => Role::ScrollBar,
        0x08 => Role::Alert,
        0x09 => Role::Window,
        0x0b => Role::Menu,
        0x0c if n.checkable => Role::MenuItemCheckBox,
        0x0c => Role::MenuItem,
        0x0d | 0x1f => Role::Tooltip,
        0x0e => Role::Application,
        0x0f | 0x84 => Role::Document,
        0x11 | 0x35 | 0x36 | 0x37 => Role::Canvas,
        0x12 => Role::Dialog,
        0x13 | 0x14 => Role::Group,
        0x0a if !n.name.is_empty() => Role::Group,
        0x15 | 0x3e => Role::Splitter,
        0x16 => Role::Toolbar,
        0x17 => Role::Status,
        0x18 => Role::Table,
        0x19 => Role::ColumnHeader,
        0x1a => Role::RowHeader,
        0x1c => Role::Row,
        0x1d => Role::Cell,
        0x1e => Role::Link,
        0x21 if cfg!(target_os = "macos") => Role::ListBox,
        0x21 => Role::List,
        // macOS has no item of a list but a group, whose name VoiceOver doesn't take for something to choose.
        0x22 if cfg!(target_os = "macos") && is_choice(n) => Role::ListBoxOption,
        0x22 => Role::ListItem,
        0x23 => Role::Tree,
        0x24 => Role::TreeItem,
        0x25 => Role::Tab,
        0x26 => Role::TabPanel,
        0x28 => Role::Image,
        0x29 => Role::Label,
        0x2a if n.password => Role::PasswordInput,
        0x2a if n.search => Role::SearchInput,
        0x2a if n.multi_line => Role::MultilineTextInput,
        0x2a | 0x32 => Role::TextInput,
        // A checkable button is what macOS calls a switch.
        0x2b if n.checkable => Role::Switch,
        0x2b if n.default_button => Role::DefaultButton,
        0x2b | 0x38 | 0x39 | 0x3a => Role::Button,
        0x2c => Role::CheckBox,
        0x2d => Role::RadioButton,
        0x2e if n.editable => Role::EditableComboBox,
        0x2e => Role::ComboBox,
        0x27 if cfg!(target_os = "linux") => Role::Unknown,
        0x27 | 0x30 => Role::ProgressIndicator,
        0x31 | 0x33 => Role::Slider,
        0x34 => Role::SpinButton,
        0x3c => Role::TabList,
        0x3d => Role::Timer,
        0x81 => Role::Terminal,
        0x83 => Role::Paragraph,
        0x85 => Role::Section,
        0x86 => Role::Status,
        0x87 => Role::Switch,
        0x404 => Role::ColorWell,
        0x40e => Role::Footer,
        0x410 => Role::Form,
        0x414 => Role::Heading,
        0x41b => Role::Note,
        0x42c => Role::Complementary,
        // One that Rune has no word for, but the page has something to say of.
        _ if !n.name.is_empty() || !n.actions.is_empty() => Role::Group,
        _ => Role::GenericContainer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_scene::Announcement;

    #[test]
    fn lines_are_where_rune_looks_for_them() {
        use rune_a11y::long_text::{Text, bounding_boxes, byte_at_point, long_text};
        let line = |range, y, letters| dux_scene::AccessLine {
            range,
            rect: dux_scene::Rect::new(10.0, y, 20.0, 8.0),
            letters,
        };
        let field = AccessNode {
            id: 8,
            parent: Some(7),
            role: 0x2a,
            value: "ab cd\ne".into(),
            text_selection: Some((0, 0)),
            multi_line: true,
            enabled: true,
            lines: vec![
                line(0..3, 0.0, vec![(1, 0.0, 6.0), (1, 6.0, 6.0), (1, 12.0, 3.0)]),
                line(3..6, 8.0, vec![(1, 0.0, 6.0), (1, 6.0, 6.0), (1, 12.0, 0.0)]),
            ],
            ..Default::default()
        };
        let root = AccessNode { id: 7, ..Default::default() };
        let tree = AccessTree { nodes: vec![root, field], ..Default::default() };
        let tree = rune_a11y::A11yTree::new(update(&tree, 2.0, None), true);
        let root = tree.root();
        let field = root.children().next().unwrap();
        let (text, _) = long_text(&field).unwrap();
        assert_eq!(bounding_boxes(&field, text, 1, 2), [Rect::new(32.0, 0.0, 44.0, 16.0)]);
        assert_eq!(bounding_boxes(&field, text, 1, 5).len(), 2);
        let at = |x, y| byte_at_point(&field, Text("ab cd\ne"), rune_a11y::Point::new(x, y), true);
        assert_eq!((at(34.0, 4.0), at(22.0, 20.0)), (Some(1), Some(3)));
    }

    #[test]
    fn only_a_field_open_to_edits_takes_text_for_its_selection() {
        let field = AccessNode {
            role: 0x2a,
            text_selection: Some((1, 3)),
            actions: vec![AccessAction::SetValue(String::new())],
            enabled: true,
            ..Default::default()
        };
        let takes = |n: &AccessNode| node(n, 1.0).supports_action(Action::ReplaceSelectedText);
        assert!(takes(&field));
        assert!(!takes(&AccessNode { enabled: false, ..field.clone() }));
        assert!(!takes(&AccessNode { read_only: true, ..field.clone() }));
        assert!(!takes(&AccessNode { password: true, ..field.clone() }));
        assert!(!takes(&AccessNode { actions: vec![], ..field.clone() }));
        assert!(!takes(&AccessNode { text_selection: None, ..field }));
        let r = ActionRequest {
            action: Action::ReplaceSelectedText,
            target_tree: TreeId::ROOT,
            target_node: NodeId(8),
            data: Some(ActionData::Value("new".into())),
        };
        let action = AccessAction::Edit(dux_scene::AccessEdit::Replace("new".into()));
        assert_eq!(asked(r, &AccessTree::default()), Some(WindowEvent::AccessAction { node: 8, action }));
    }

    #[test]
    fn trees_translate() {
        let n = |id, parent, role, name: &str| AccessNode {
            id,
            parent,
            role,
            name: name.into(),
            rect: dux_scene::Rect::new(1.0, 2.0, 10.0, 20.0),
            enabled: true,
            ..Default::default()
        };
        let mut tree = AccessTree {
            application_name: String::new(),
            nodes: vec![n(7, None, 0, "Main"), n(8, Some(7), 0x2b, "Save"), n(9, Some(7), 0x29, "Hello")],
            focus: Some(8),
            announcement: None,
        };
        tree.nodes[1].actions = vec![AccessAction::Press];
        let u = update(&tree, 2.0, None);
        assert_eq!((u.tree.unwrap().root, u.focus), (NodeId(7), NodeId(8)));
        assert_eq!(u.nodes[0].1.children(), [NodeId(8), NodeId(9)]);
        assert_eq!((u.nodes[1].1.role(), u.nodes[1].1.label()), (Role::Button, Some("Save")));
        assert!(u.nodes[1].1.supports_action(Action::Click));
        assert_eq!(u.nodes[1].1.bounds(), Some(Rect::new(2.0, 4.0, 22.0, 44.0)));
        assert_eq!(u.nodes[2].1.value(), Some("Hello"));
        let root = update(&tree, 1.0, Some("Notes")).nodes.remove(0).1;
        assert_eq!((root.role(), root.label()), (Role::Window, Some("Notes")));
        tree.announcement = Some(Announcement { id: 10, message: "Saved".into(), assertive: false });
        let u = update(&tree, 1.0, None);
        assert_eq!(u.nodes[0].1.children(), [NodeId(8), NodeId(9), NodeId(10)]);
        assert_eq!((u.nodes[3].1.label(), u.nodes[3].1.live()), (Some("Saved"), Some(Live::Polite)));
        tree.focus = Some(99);
        assert_eq!(update(&tree, 1.0, None).focus, NodeId(7));
        assert_eq!(update(&AccessTree::default(), 1.0, None).nodes.len(), 1);
    }
}
