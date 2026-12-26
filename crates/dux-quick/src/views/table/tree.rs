//! Rows in a tree are the visible preorder of expanded model paths.
use super::*;
class! {pub TREE "TreeView":TABLE,mod tree_view{
    attached:ATT;
    props{ROOT "rootIndex":Ty::Var;}
    signals{EXPANDED "expanded"("row","depth");COLLAPSED "collapsed"("row","recursively");}
    methods{
        "depth"=>|o,a|Ok(path(o,num(a,0)).map_or(-1,|p|(p.len()-state(o).adapter().root.get()) as i32-1).into());
        "isExpanded"=>|o,a|Ok(expanded(o,num(a,0)).into());
        "expand"=>|o,a|Ok(change(o,num(a,0),true,1));
        "collapse"=>|o,a|Ok(change(o,num(a,0),false,1));
        "toggleExpanded"=>|o,a|Ok(change(o,num(a,0),!expanded(o,num(a,0)),1));
        "expandRecursively"=>|o,a|Ok(change(o,num(a,0),true,num(a,1)));
        "collapseRecursively"=>|o,a|Ok(change(o,num(a,0),false,-1));
        "expandToIndex"=>|o,a|Ok(reveal(o,a));
    }
}}
fn path(o: &Obj, row: i32) -> Option<Vec<usize>> {
    state(o).adapter.get()?.state::<model::Cells>()?.path(row as usize)
}
fn expanded(o: &Obj, row: i32) -> bool {
    path(o, row).is_some_and(|p| state(o).adapter().expanded.borrow().contains(&p))
}
fn change(o: &Obj, row: i32, open: bool, depth: i32) -> Value {
    let s = state(o);
    if s.adapter.get().is_none() {
        return Value::Undefined;
    }
    let m = s.adapter();
    let mut stack = if row == -1 {
        (0..o.num(t::ROWS) as usize).filter_map(|i| m.path(i)).filter(|p| p.len() == 1 + m.root.get()).collect()
    } else {
        path(o, row).into_iter().collect::<Vec<_>>()
    };
    let mut changed = false;
    let start = stack.first().map_or(0, Vec::len);
    while let Some(p) = stack.pop() {
        if !open {
            let mut expanded = m.expanded.borrow_mut();
            let before = expanded.len();
            expanded.retain(|q| if depth == 1 { q != &p } else { !q.starts_with(&p) });
            changed |= expanded.len() != before;
        } else {
            let n = m.children(o, &p);
            if n == 0 || p.len() >= 256 {
                continue;
            }
            if depth < 0 || p.len() + 1 - start < depth as usize {
                for i in 0..n {
                    let mut child = p.clone();
                    child.push(i);
                    stack.push(child)
                }
            }
            changed |= m.expanded.borrow_mut().insert(p);
        }
    }
    if changed {
        s.reset(o);
        if open {
            o.emit(tree_view::EXPANDED, &[row.into(), depth.into()])
        } else {
            o.emit(tree_view::COLLAPSED, &[row.into(), (depth != 1).into()])
        }
    }
    Value::Undefined
}

fn reveal(o: &Obj, a: &[Value]) -> Value {
    let Some((path, _)) = o.obj(t::MODEL).and_then(|m| index::path(&m, a.first()?)) else { return Value::Undefined };
    let s = state(o);
    if s.adapter.get().is_none() {
        return Value::Undefined;
    }
    let cells = s.adapter();
    let mut first = None;
    for depth in cells.root.get() + 1..path.len() {
        if cells.expanded.borrow_mut().insert(path[..depth].to_vec()) {
            first.get_or_insert(depth);
        }
    }
    if let Some(first) = first {
        s.reset(o);
        let row = cells.paths.borrow().iter().position(|r| r == &path[..first]);
        if let Some(row) = row {
            o.emit(tree_view::EXPANDED, &[row.into(), (path.len() - first).into()])
        }
    }
    Value::Undefined
}
