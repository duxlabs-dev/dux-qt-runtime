use super::*;

#[derive(Clone)]
pub(crate) struct Registry {
    pub callback: Value,
    pub entries: Vec<Registration>,
}
#[derive(Clone)]
pub(crate) struct Registration {
    pub target: Id,
    pub token: Option<Id>,
    pub held: Value,
}
pub(crate) fn setup(vm: &mut Vm) {
    let w = vm.plain(vm.realm.object_proto);
    vm.ctor("WeakRef", 1, weak_ref, w, Value::Obj(w));
    vm.method(w, "deref", 0, deref);
    let r = vm.plain(vm.realm.object_proto);
    vm.ctor("FinalizationRegistry", 1, registry, r, Value::Obj(r));
    vm.method(r, "register", 2, register);
    vm.method(r, "unregister", 1, unregister);
    for (id, name) in [(w, "WeakRef"), (r, "FinalizationRegistry")] {
        let tag = vm.static_str(name);
        vm.define_hidden(id, SYM_TO_STRING_TAG, tag);
    }
}

fn weak_ref(vm: &mut Vm, this: Value, args: &[Value], id: Id) -> Res {
    let (Value::Uninit, Value::Obj(target)) = (this, arg(args, 0)) else {
        return Err(vm.type_error("Expected new WeakRef(object)"));
    };
    let id = vm.alloc(Obj::new(
        vm.native_data(id).as_obj(),
        Kind::WeakRef(Some(target)),
    ));
    vm.gc_new_weak(id);
    Ok(Value::Obj(id))
}
fn deref(vm: &mut Vm, this: Value, _: &[Value], _: Id) -> Res {
    if let Value::Obj(id) = this
        && let Kind::WeakRef(target) = vm.heap[id as usize].kind
    {
        let Some(target) = target else {
            return Ok(Value::Undef);
        };
        let v = Value::Obj(target);
        if vm.gc_is_doomed(v) {
            return Ok(Value::Undef);
        }
        if vm.heap.marking {
            vm.gc_shade_value(v)
        }
        return Ok(v);
    }
    Err(vm.type_error("Expected a WeakRef"))
}

fn registry(vm: &mut Vm, this: Value, args: &[Value], id: Id) -> Res {
    let callback = arg(args, 0);
    if !matches!(this, Value::Uninit) || !vm.is_callable(&callback) {
        return Err(vm.type_error("Expected new FinalizationRegistry(callback)"));
    }
    let id = vm.alloc(Obj::new(
        vm.native_data(id).as_obj(),
        Kind::Registry(Box::new(Registry {
            callback,
            entries: vec![],
        })),
    ));
    vm.gc_new_weak(id);
    Ok(Value::Obj(id))
}
fn register(vm: &mut Vm, this: Value, args: &[Value], _: Id) -> Res {
    let Value::Obj(target) = arg(args, 0) else {
        return Err(vm.type_error("Expected an object target"));
    };
    let held = arg(args, 1);
    if held.as_obj() == Some(target) {
        return Err(vm.type_error("Target and holdings must differ"));
    }
    let token = match arg(args, 2) {
        Value::Undef => None,
        Value::Obj(t) => Some(t),
        _ => return Err(vm.type_error("Expected an object token")),
    };
    if vm.heap.marking {
        vm.gc_shade_value(held)
    }
    if let Value::Obj(id) = this
        && let Kind::Registry(r) = &mut vm.heap[id as usize].kind
    {
        r.entries.push(Registration {
            target,
            held,
            token,
        });
        return Ok(Value::Undef);
    }
    Err(vm.type_error("Expected a FinalizationRegistry"))
}
fn unregister(vm: &mut Vm, this: Value, args: &[Value], _: Id) -> Res {
    let Value::Obj(token) = arg(args, 0) else {
        return Err(vm.type_error("Expected an object token"));
    };
    if let Value::Obj(id) = this
        && let Kind::Registry(r) = &mut vm.heap[id as usize].kind
    {
        let n = r.entries.len();
        r.entries.retain(|e| e.token != Some(token));
        return Ok(Value::Bool(r.entries.len() != n));
    }
    Err(vm.type_error("Expected a FinalizationRegistry"))
}
