use super::*;

#[derive(Clone, Copy)]
pub(crate) struct Proxy {
    pub target: Id,
    pub handler: Option<Id>,
    pub callable: bool,
}
pub(crate) fn setup(vm: &mut Vm) {
    let r = vm.plain(vm.realm.object_proto);
    vm.global("Reflect", Value::Obj(r));
    let tag = vm.static_str("Reflect");
    vm.heap[r as usize]
        .props
        .push_new(SYM_TO_STRING_TAG, tag, 0, &mut vm.shapes);
    for (name, n) in [
        ("apply", 3),
        ("construct", 2),
        ("defineProperty", 3),
        ("deleteProperty", 2),
        ("get", 2),
        ("getOwnPropertyDescriptor", 2),
        ("getPrototypeOf", 1),
        ("has", 2),
        ("isExtensible", 1),
        ("ownKeys", 1),
        ("preventExtensions", 1),
        ("set", 3),
        ("setPrototypeOf", 2),
    ] {
        vm.method(r, name, n, reflect);
    }
    let p = vm.native_fn("Proxy", 2, proxy, Value::Undef);
    let id = p.as_obj().unwrap();
    if let Kind::Native { ctor, .. } = &mut vm.heap[id as usize].kind {
        *ctor = true
    }
    vm.method(id, "revocable", 2, revocable);
    vm.global("Proxy", p);
}
fn proxy(vm: &mut Vm, this: Value, args: &[Value], _: Id) -> Res {
    if !matches!(this, Value::Uninit) {
        return Err(vm.type_error("Proxy requires new"));
    }
    let (Value::Obj(target), Value::Obj(handler)) = (arg(args, 0), arg(args, 1)) else {
        return Err(vm.type_error("Expected a proxy target and handler"));
    };
    let o = &vm.heap[target as usize];
    let proxy = Proxy {
        target,
        handler: Some(handler),
        callable: o.is_callable(),
    };
    Ok(Value::Obj(
        vm.alloc(Obj::new(o.proto(), Kind::Proxy(proxy))),
    ))
}
fn revocable(vm: &mut Vm, _: Value, args: &[Value], id: Id) -> Res {
    let p = proxy(vm, Value::Uninit, args, id)?;
    let revoke = vm.native_fn("", 0, revoke, p);
    let o = vm.plain(vm.realm.object_proto);
    for (key, v) in [("proxy", p), ("revoke", revoke)] {
        let k = vm.atoms.intern_static(key);
        vm.define_marked(o, k, v);
    }
    Ok(Value::Obj(o))
}
fn revoke(vm: &mut Vm, _: Value, _: &[Value], id: Id) -> Res {
    if let Value::Obj(p) = vm.native_data(id)
        && let Kind::Proxy(p) = &mut vm.heap[p as usize].kind
    {
        p.handler = None;
    }
    Ok(Value::Undef)
}

fn reflect(vm: &mut Vm, _: Value, args: &[Value], id: Id) -> Res {
    let Kind::Native { name, .. } = vm.heap[id as usize].kind else {
        return Ok(Value::Undef);
    };
    let op = vm.atoms.text(name).to_owned();
    let mut args = args.to_vec();
    if matches!((&*op, args.len()), ("get" | "construct", 2) | ("set", 3)) {
        args.push(args[0]);
    }
    if matches!(
        &*op,
        "get" | "set" | "deleteProperty" | "defineProperty" | "getOwnPropertyDescriptor" | "has"
    ) && !args.is_empty()
    {
        let k = vm.key_of(&arg(&args, 1))?;
        if args.len() < 2 {
            args.push(Value::Undef)
        }
        args[1] = crate::conversion::key_value(vm, k)
    }
    vm.reflect(&op, &args)
}

pub(crate) fn call_proxy(vm: &mut Vm, this: Value, args: &[Value], id: Id) -> Res {
    let a = vm.new_array(args.to_vec());
    vm.reflect("apply", &[Value::Obj(id), this, a])
}

impl Vm {
    pub(crate) fn proxy_get(&mut self, id: Id, k: Atom, receiver: Value) -> Res {
        self.reflect(
            "get",
            &[
                Value::Obj(id),
                crate::conversion::key_value(self, k),
                receiver,
            ],
        )
    }
    pub(crate) fn proxy_keys(&mut self, id: Id, enumerable: bool) -> Result<Vec<Atom>, Value> {
        let o = Value::Obj(id);
        let list = self.reflect("ownKeys", &[o])?;
        let keys = array_like(self, &list)?;
        let mut out = Vec::new();
        let mut seen = rustc_hash::FxHashSet::default();
        for key in keys {
            if !matches!(key, Value::Str(_) | Value::Sym(_)) {
                return Err(self.type_error("Invalid proxy property key"));
            }
            let k = self.key_of(&key)?;
            if !seen.insert(k) {
                return Err(self.type_error("Duplicate proxy property key"));
            }
            if enumerable {
                if self.atoms.is_symbol(k) {
                    continue;
                }
                let d = self.reflect("getOwnPropertyDescriptor", &[o, key])?;
                let Value::Obj(d) = d else { continue };
                let e = self.atoms.intern_static("enumerable");
                let v = self.get_calling(d, e)?;
                if !self.truthy(&v) {
                    continue;
                }
            }
            out.push(k);
        }
        Ok(out)
    }
    pub(crate) fn reflect(&mut self, op: &str, args: &[Value]) -> Res {
        let mut target = arg(args, 0);
        let mut forwarded = Vec::new();
        let mut args = args;
        let id = loop {
            let Value::Obj(id) = target else {
                return Err(self.type_error("Reflect requires an object target"));
            };
            let Kind::Proxy(p) = self.heap[id as usize].kind else {
                break id;
            };
            if self.stack_remaining() < 64 * 1024 {
                return Err(self.range_error("Maximum call stack size exceeded"));
            }
            let Some(h) = p.handler else {
                return Err(self.type_error("Revoked proxy"));
            };
            let key = self.intern_key(op)?;
            let trap = self.get_calling(h, key)?;
            target = Value::Obj(p.target);
            if forwarded.is_empty() {
                forwarded = args.to_vec()
            }
            forwarded[0] = target;
            if !trap.is_nullish() {
                let v = self.call(&trap, Value::Obj(h), &forwarded)?;
                if matches!(op, "get" | "set" | "has" | "deleteProperty") {
                    let key = self.key_of(&arg(&forwarded, 1))?;
                    if let Some(slot) = self.own_slot(p.target, key)
                        && !slot.configurable
                    {
                        use crate::accessors::SlotValue;
                        let invalid = match (op, slot.value) {
                            ("get", SlotValue::Data(x)) if !slot.writable => {
                                !self.same_value(&x, &v)
                            }
                            ("get", SlotValue::Accessor(Value::Undef, _)) => {
                                !matches!(v, Value::Undef)
                            }
                            ("set", SlotValue::Data(x)) if !slot.writable => {
                                self.truthy(&v) && !self.same_value(&x, &arg(&forwarded, 2))
                            }
                            ("set", SlotValue::Accessor(_, Value::Undef)) => self.truthy(&v),
                            ("has", _) => !self.truthy(&v),
                            ("deleteProperty", _) => self.truthy(&v),
                            _ => false,
                        };
                        if invalid {
                            return Err(
                                self.type_error("Proxy trap violates a non-configurable property")
                            );
                        }
                    }
                }
                return match op {
                    "has" | "set" | "deleteProperty" | "isExtensible" | "preventExtensions"
                    | "setPrototypeOf" | "defineProperty" => Ok(Value::Bool(self.truthy(&v))),
                    "construct" | "ownKeys" if v.as_obj().is_none() => {
                        Err(self.type_error("Proxy trap must return an object"))
                    }
                    _ => Ok(v),
                };
            }
        };
        if !forwarded.is_empty() {
            args = &forwarded
        }
        let key = arg(args, 1);
        match op {
            "apply" | "construct" => {
                if !self.is_callable(&target) {
                    return Err(self.type_error("Expected a function"));
                }
                let list = arg(args, if op == "apply" { 2 } else { 1 });
                if list.as_obj().is_none() {
                    return Err(self.type_error("Expected an array-like argument list"));
                }
                let values = array_like(self, &list)?;
                if op == "apply" {
                    return self.call(&target, key, &values);
                }
                let nt = args.get(2).copied().unwrap_or(target);
                if !self.constructible(nt) || !self.constructible(target) {
                    return Err(self.type_error("Expected a constructor"));
                }
                let n = self.stack.len();
                self.push(target);
                self.push(Value::Undef);
                for &a in &values {
                    self.push(a)
                }
                let old = self.new_target;
                if nt.as_obj() != Some(id) {
                    self.new_target = nt.as_obj()
                }
                let result = match self.construct_op(values.len()) {
                    Ok(true) => self.drive_entered(false),
                    Ok(false) => Ok(self.pop()),
                    Err(e) => Err(e),
                };
                self.new_target = old;
                self.stack.truncate(n);
                result
            }
            "get" => {
                let k = self.key_of(&key)?;
                self.get_calling_with(id, k, args.get(2).copied().unwrap_or(target))
            }
            "set" => {
                let k = self.key_of(&key)?;
                let value = arg(args, 2);
                let receiver = args.get(3).copied().unwrap_or(target);
                if let Some(a) = self.accessor_on_chain(id, k) {
                    if !self.is_callable(&a.set) {
                        return Ok(Value::Bool(false));
                    }
                    self.call(&a.set, receiver, &[value])?;
                } else {
                    let Some(dest) = receiver.as_obj() else {
                        return Ok(Value::Bool(false));
                    };
                    let mut owner = Some(id);
                    let mut links = 0;
                    while let Some(obj) = owner {
                        if let Some(slot) = self.own_slot(obj, k) {
                            if !slot.writable {
                                return Ok(Value::Bool(false));
                            }
                            break;
                        }
                        owner = self.climb(&mut links, self.heap[obj as usize].proto());
                    }
                    if matches!(self.heap[dest as usize].kind, Kind::Proxy(_)) {
                        let current = self.reflect("getOwnPropertyDescriptor", &[receiver, key])?;
                        let desc = self.new_object();
                        if current.as_obj().is_some() {
                            let d = self.property_descriptor(&current)?;
                            if d.is_accessor() || d.writable != Some(true) {
                                return Ok(Value::Bool(false));
                            }
                        } else {
                            for name in ["writable", "configurable", "enumerable"] {
                                let name = self.atoms.intern_static(name);
                                self.define(desc, name, Value::Bool(true));
                            }
                        }
                        let name = self.atoms.intern_static("value");
                        self.define(desc, name, value);
                        return self.reflect("defineProperty", &[receiver, key, Value::Obj(desc)]);
                    }
                    match self.own_slot(dest, k) {
                        Some(slot) if !slot.writable => return Ok(Value::Bool(false)),
                        None if self.heap[dest as usize].flags & NON_EXTENSIBLE != 0 => {
                            return Ok(Value::Bool(false));
                        }
                        _ => {}
                    }
                    self.set(&receiver, k, value)?;
                }
                Ok(Value::Bool(true))
            }
            "has" => self.has_property(&target, &key).map(Value::Bool),
            "deleteProperty" => {
                let k = self.key_of(&key)?;
                if self.own_slot(id, k).is_some_and(|s| !s.configurable) {
                    return Ok(Value::Bool(false));
                }
                self.delete_computed(&target, k, false, true).map(Value::Bool)
            }
            "ownKeys" => {
                let keys = self
                    .listed_keys(id)?
                    .into_iter()
                    .map(|k| crate::conversion::key_value(self, k))
                    .collect();
                Ok(self.new_array(keys))
            }
            "getOwnPropertyDescriptor" => {
                object_get_own_property_descriptor(self, Value::Undef, args, id)
            }
            "getPrototypeOf" => object_get_prototype_of(self, Value::Undef, args, id),
            "setPrototypeOf" => {
                if !matches!(key, Value::Null | Value::Obj(_)) {
                    return Err(self.type_error("Invalid prototype"));
                }
                Ok(Value::Bool(
                    object_set_prototype_of(self, Value::Undef, args, id).is_ok(),
                ))
            }
            "defineProperty" => {
                let k = self.key_of(&key)?;
                self.reading(|vm| {
                    let d = vm.property_descriptor(&arg(args, 2))?;
                    if vm.reads_pending() {
                        return Ok(Value::Undef);
                    }
                    vm.define_own_property(id, k, &d).map(Value::Bool)
                })
            }
            "isExtensible" => object_is_extensible(self, Value::Undef, args, id),
            "preventExtensions" => {
                object_prevent_extensions(self, Value::Undef, args, id)?;
                Ok(Value::Bool(true))
            }
            _ => Err(self.type_error("Unknown reflection operation")),
        }
    }
}
