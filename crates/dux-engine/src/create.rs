//! Making objects from linked documents.
//!
//! A tree is made in two parts, as in Qt. First every object, its literal values and handlers. Then, from the last one
//! made to the first: bindings run, objects complete, and `Component.onCompleted` runs. In between, whoever asked for
//! the tree gives it a parent and initial values.

use std::rc::Rc;

pub use dux_qml::unit::Pos;

use crate::atom::Atom;
use crate::binding::{Batch, Binding, Handle, Pending, Shared, Source};
use crate::builtin;
use crate::context::{Ctx, Scope};
use crate::engine::Engine;
use crate::error::Error;
use crate::link::{Custom, Doc, Initial, Plan, Step, StepKind, Translation};
use crate::object::{Alias, Handler, Obj, WeakObj};
use crate::types::{Member, PropTy, Slot, Ty, Type, flag};
use crate::value::Value;

/// What a component makes.
#[derive(Clone)]
pub enum Recipe {
    /// An instance of a type: `Qt.createComponent("Foo.qml")`.
    Type(Rc<Type>),
    /// An object written in a document, for the component instance it is in.
    Object { doc: Doc, object: u32, ctx: Ctx },
    /// The same as part of that instance, not one of its own.
    Part { doc: Doc, object: u32, ctx: Ctx },
}

/// Only a shared site needs both a
/// destination and its calculation, with its position among ordinary sites.
#[derive(Default)]
struct First {
    local: Vec<Handle>,
    shared: Vec<(usize, WeakObj, Rc<Shared>)>,
}

impl First {
    fn push(&mut self, b: Pending) {
        match b {
            Pending::Local(b) => self.local.push(b),
            Pending::Shared(o, node) => self.shared.push((self.local.len(), o, node)),
        }
    }
    fn reverse(&mut self) {
        self.local.reverse();
        self.shared.reverse();
        for (at, ..) in &mut self.shared {
            *at = self.local.len() - *at;
        }
    }
    fn pop(&mut self) -> Option<Pending> {
        if self.shared.last().is_some_and(|(at, ..)| *at == self.local.len()) {
            let (_, o, node) = self.shared.pop()?;
            return Some(Pending::Shared(o, node));
        }
        self.local.pop().map(Pending::Local)
    }
}

/// A tree whose bindings haven't run. Dropping it unfinished destroys it.
pub struct Making {
    engine: Engine,
    /// Whether the engine counts it among those being made.
    counted: bool,
    root: Option<Obj>,
    made: Vec<Obj>,
    bindings: First,
    batch: Batch,
    plan: Option<Rc<Plan>>,
    learn: Option<[usize; 4]>,
    /// Qt runs bindings on [`flag::BINDABLE`] properties after ordinary bindings, in installation order.
    bindable: First,
    /// Objects with a `Component` attached, in the order it was.
    attached: Vec<Obj>,
    interceptors: Vec<Obj>,
    aliases: Vec<(Obj, Slot, Ctx, Rc<[Atom]>, Pos)>,
    alias_writes: Vec<(Obj, Slot, u32, usize)>,
    /// What a `Binding` gets only once the first bindings ran: its handlers, and values of the properties a document
    /// declares in it. So they don't hear of its first values.
    late: Vec<(Obj, Doc, u32, Ctx)>,
    required: Vec<(Obj, Slot, Option<(Doc, Pos)>)>,
}

/// What a document gives a type for a name it doesn't declare.
pub enum CustomValue {
    Value(Value),
    /// Code, and the scope it runs in.
    Script {
        scope: Rc<Scope>,
        func: u32,
    },
    Object(Obj),
}

type R<T> = Result<T, Error>;

struct Level<'a> {
    obj: &'a Obj,
    ctx: &'a Ctx,
    scope: Option<Rc<Scope>>,
}

impl Level<'_> {
    fn scope(&self) -> Rc<Scope> {
        self.scope.clone().unwrap_or_else(|| self.obj.scope(self.ctx))
    }
}

impl Making {
    /// `extra` holds names for the new objects' code, such as a delegate's `index`. `within` is the component instance
    /// a type's names are looked up in after its own.
    pub fn start(
        engine: &Engine,
        recipe: &Recipe,
        parent: Option<&Obj>,
        extra: Option<&Obj>,
        within: Option<&Ctx>,
    ) -> R<Self> {
        engine.making_starts();
        let plan = || match recipe {
            Recipe::Type(ty) => ty.object.as_ref().and_then(|(doc, i)| doc.cached_plan(*i)),
            Recipe::Object { doc, object, .. } | Recipe::Part { doc, object, .. } => doc.cached_plan(*object),
        };
        let cached = plan();
        let mut m = Self::empty(engine, cached);
        let before = engine.assemble(true);
        let root = m.assemble(recipe, parent, extra, within);
        engine.assemble(before);
        let root = root?;
        root.keep(!matches!(recipe, Recipe::Part { .. }));
        m.root = Some(root);
        if let Some(p) = plan() {
            // A single window gains nothing from a saved layout. Learn it
            // on repetition, when roles like index can differ from zero.
            if p.binding_count.get() != 0 && p.layout.borrow().is_none() && m.made.len() >= 2 {
                m.learn = Some([
                    m.bindings.local.len(),
                    m.bindings.shared.len(),
                    m.bindable.local.len(),
                    m.bindable.shared.len(),
                ]);
            }
            m.plan = Some(p);
        }
        m.bindable.reverse();
        Ok(m)
    }

    fn empty(engine: &Engine, cached: Option<Rc<crate::link::Plan>>) -> Self {
        let layout = cached.as_ref().and_then(|p| {
            let mut layout = p.layout.borrow_mut();
            let next = layout.as_ref()?.next();
            *layout = Some(next.clone());
            Some(next)
        });
        let [local, shared, bindable, later] = layout.as_ref().map_or([0; 4], |l| l.queues);
        Self {
            engine: engine.clone(),
            counted: true,
            root: None,
            made: Vec::with_capacity(layout.as_ref().map_or(0, |l| l.object_count())),
            plan: None,
            learn: None,
            bindings: First { local: Vec::with_capacity(local), shared: Vec::with_capacity(shared) },
            batch: Batch::new(engine, cached.as_ref().map_or(0, |p| p.binding_count.get()), layout.as_ref()),
            bindable: First { local: Vec::with_capacity(bindable), shared: Vec::with_capacity(later) },
            attached: Vec::new(),
            interceptors: Vec::new(),
            aliases: Vec::new(),
            alias_writes: Vec::new(),
            late: Vec::new(),
            required: Vec::new(),
        }
    }

    pub(crate) fn children(owner: &Obj, children: &[(Slot, Ctx, u32)]) -> R<()> {
        let engine = owner.engine();
        engine.making_starts();
        let mut m = Self::empty(engine, None);
        let before = engine.assemble(true);
        let built = children.iter().try_for_each(|(slot, ctx, index)| {
            let child = m.object(ctx.doc(), *index, ctx, Some(owner), false)?;
            match owner.ty().props[*slot].ty {
                PropTy::ListOf(_) | PropTy::Native(Ty::List(_)) => append(owner, *slot, &child),
                _ => {
                    owner.unbind(*slot, None);
                    owner.set(*slot, child);
                }
            }
            Ok::<_, Error>(())
        });
        engine.assemble(before);
        m.bindable.reverse();
        // Those made before one that failed stay. Qt doesn't ask any of them for required properties.
        m.go_on(&|| true);
        built
    }

    fn assemble(&mut self, recipe: &Recipe, parent: Option<&Obj>, extra: Option<&Obj>, within: Option<&Ctx>) -> R<Obj> {
        match recipe {
            Recipe::Type(ty) => self.instance(ty, parent, extra, within),
            Recipe::Object { doc, object, ctx } => {
                let index = doc.unit().component_of(*object);
                let own = doc.component(index).is_some_and(|c| c.root == *object && c.outer.is_some());
                let ctx = if own {
                    Ctx::new(doc, index, Some(ctx.clone()))
                } else {
                    Ctx::implicit(doc, *object, Some(ctx.clone()))
                };
                ctx.set_extra(extra.cloned());
                self.object(doc, *object, &ctx, parent, true)
            }
            Recipe::Part { doc, object, ctx } => self.object(doc, *object, ctx, parent, false),
        }
    }

    fn instance(&mut self, ty: &Rc<Type>, parent: Option<&Obj>, extra: Option<&Obj>, within: Option<&Ctx>) -> R<Obj> {
        let obj = self.new_object(ty, within.cloned(), parent);
        // Names for a document made by its name are looked up in a level of their own around it.
        let within = match (extra, &ty.object) {
            (Some(extra), Some((doc, _))) => {
                let ctx = Ctx::new(doc, 0, within.cloned());
                ctx.set_extra(Some(extra.clone()));
                Some(ctx)
            }
            _ => within.cloned(),
        };
        // A standalone document made entirely of literals has no code that
        // needs its context. A native setter can still request it through ctx().
        if within.is_none()
            && let Some((doc, 0)) = &ty.object
            && ty.base.as_ref().is_none_or(|b| b.docs.is_empty())
            && let plan = doc.plan(0)?
            && !plan.scoped
            && plan.aliases.is_empty()
            && plan
                .steps
                .iter()
                .all(|s| matches!(&s.kind, StepKind::Set { value, .. } if !matches!(value, Initial::Undefined)))
        {
            obj.reserve_ctx();
            for step in &plan.steps {
                let StepKind::Set { slot, field, value } = &step.kind else { unreachable!() };
                Self::set(&obj, *slot, *field, value.value()).map_err(|e| e.at(doc.url(), step.pos))?;
            }
        } else {
            self.levels(&obj, ty, within.as_ref(), true)?;
        }
        for slot in &ty.required {
            self.required.push((obj.clone(), *slot, None));
        }
        Ok(obj)
    }

    fn new_object(&mut self, ty: &Rc<Type>, ctx: Option<Ctx>, parent: Option<&Obj>) -> Obj {
        let obj = Obj::in_block(&self.engine, ty.clone(), ctx, self.batch.block.as_ref(), self.made.len());
        obj.set_parent(parent);
        self.made.push(obj.clone());
        obj
    }

    pub fn root(&self) -> &Obj {
        self.root.as_ref().expect("a tree that started has a root")
    }

    fn required_error(obj: Obj, slot: Slot, at: Option<(Doc, Pos)>) -> Error {
        let name = obj.ty().props[slot].name;
        let e = Error::new(format!("Required property {name} was not initialized"));
        // Where it is declared, or else where the object is.
        let declared = std::iter::successors(Some(&**obj.ty()), |t| t.base.as_deref()).find_map(|t| {
            let (doc, i) = t.object.as_ref()?;
            let o = doc.unit().object(*i)?;
            let p = o.properties.iter().find(|p| *p.name == *name.str())?;
            // `required x` alone declares nothing.
            Some((doc, if matches!(p.ty, dux_qml::unit::PropertyType::Inherited) { o.pos } else { p.pos }))
        });
        match declared.or_else(|| at.as_ref().map(|(doc, pos)| (doc, *pos))) {
            Some((doc, pos)) => e.at(doc.url(), pos),
            None => e,
        }
    }

    /// Runs what each document in the type's chain says about `obj`, the innermost first.
    /// `own` for the outermost, whose instance is the object's own.
    fn levels(&mut self, obj: &Obj, ty: &Rc<Type>, outer: Option<&Ctx>, own: bool) -> R<()> {
        let Some((doc, i)) = &ty.object else {
            return ty.base.as_ref().map_or(Ok(()), |b| self.levels(obj, b, outer, own));
        };
        let component = doc.unit().component_of(*i);
        let component = if doc.component(component).is_some_and(|c| c.root == *i) { component } else { 0 };
        doc.run_scripts();
        let ctx = Ctx::new(doc, component, outer.cloned());
        ctx.set_root(obj);
        if own {
            obj.set_own_ctx(&ctx);
        }
        if let Some(b) = &ty.base {
            self.levels(obj, b, Some(&ctx), false)?;
        }
        let plan = doc.plan(*i)?;
        self.fill(doc, *i, &plan, obj, &ctx, true)
    }

    /// Makes an object of a document.
    fn object(&mut self, doc: &Doc, i: u32, ctx: &Ctx, parent: Option<&Obj>, root: bool) -> R<Obj> {
        let plan = doc.plan(i)?;
        let obj = self.new_object(&plan.ty, Some(ctx.clone()), parent);
        obj.set_written(i);
        if root {
            ctx.set_root(&obj);
        }
        let declares = matches!(&plan.ty.object, Some((d, at)) if d == doc && *at == i);
        let base = if declares { plan.ty.base.as_ref() } else { Some(&plan.ty) };
        if let Some(b) = base {
            self.levels(&obj, b, Some(ctx), true)?;
        }
        for slot in &plan.required {
            self.required.push((obj.clone(), *slot, Some((doc.clone(), plan.pos))));
        }
        self.fill(doc, i, &plan, &obj, ctx, root)?;
        Ok(obj)
    }

    fn fill(&mut self, doc: &Doc, i: u32, plan: &Plan, obj: &Obj, ctx: &Ctx, root: bool) -> R<()> {
        if let Some(id) = plan.id {
            ctx.set_id(id, obj);
        }
        // The bindings, handlers and grouped writes of one document
        // level share this exact scope. Fetch it once per instance.
        let scope = plan.scoped.then(|| obj.scope(ctx));
        let level = Level { obj, ctx, scope };
        let from = self.aliases.len();
        let writes = self.alias_writes.len();
        for (slot, path, pos) in &plan.aliases {
            self.aliases.push((obj.clone(), *slot, ctx.clone(), path.clone(), *pos));
        }
        let is_late = obj.is_class(&crate::bind::BINDING) && plan.steps.iter().any(|s| Self::is_late(obj, s));
        if is_late {
            self.late.push((obj.clone(), doc.clone(), i, ctx.clone()));
        }
        for (index, s) in plan.steps.iter().enumerate() {
            if is_late && Self::is_late(obj, s) {
                continue;
            }
            // A component may use its own aliases before their target ids exist.
            if let StepKind::Group { slot, .. }
            | StepKind::Bind { slot, .. }
            | StepKind::Set { slot, .. }
            | StepKind::Translate { slot, .. }
            | StepKind::Object { slot, .. }
            | StepKind::Component { slot, .. }
            | StepKind::Append { slot, .. }
            | StepKind::On { slot, .. } = s.kind
                && obj.ty().brief(slot).has(flag::ALIAS)
                && obj.alias(slot).is_none()
            {
                self.alias_writes.push((obj.clone(), slot, i, index));
                continue;
            }
            self.step(doc, &level, obj, s).map_err(|e| e.at(doc.url(), s.pos))?;
        }
        if root {
            // All ids of the component are known, but for those in objects that waited for an alias themselves.
            loop {
                self.link_aliases(from);
                let (ready, waiting): (Vec<_>, Vec<_>) = self
                    .alias_writes
                    .split_off(writes)
                    .into_iter()
                    .partition(|(obj, slot, ..)| obj.alias(*slot).is_some());
                let last = ready.is_empty();
                let now = if last {
                    waiting
                } else {
                    self.alias_writes.extend(waiting);
                    ready
                };
                for (obj, _, i, index) in now {
                    let plan = doc.plan(i)?;
                    let s = &plan.steps[index];
                    self.step(doc, &Level { obj: &obj, ctx, scope: None }, &obj, s)
                        .map_err(|e| e.at(doc.url(), s.pos))?;
                }
                if last {
                    break;
                }
            }
            self.aliases.truncate(from);
        }
        Ok(())
    }

    fn is_late(obj: &Obj, s: &Step) -> bool {
        match s.kind {
            StepKind::Handle { .. } | StepKind::Attached { .. } => true,
            StepKind::Bind { slot, .. } => obj.ty().brief(slot).declared(),
            _ => false,
        }
    }

    fn catch_up(&mut self, (obj, doc, i, ctx): (Obj, Doc, u32, Ctx)) -> R<()> {
        let plan = doc.plan(i)?;
        let level = Level { obj: &obj, ctx: &ctx, scope: None };
        for s in plan.steps.iter().filter(|s| Self::is_late(&obj, s)) {
            self.step(&doc, &level, &obj, s).map_err(|e| e.at(doc.url(), s.pos))?;
        }
        Ok(())
    }

    /// Links those aliases from `from` on whose targets are there. An alias of an alias needs that one first.
    fn link_aliases(&mut self, from: usize) {
        let mut left = self.aliases.split_off(from);
        let mut before = left.len() + 1;
        while left.len() < before {
            before = left.len();
            left.retain(|(obj, slot, ctx, path, _)| !link_alias(obj, *slot, ctx, path));
        }
        self.aliases.extend(left);
    }

    fn bind(
        &mut self,
        target: &Obj,
        slot: Slot,
        field: Option<Atom>,
        make: impl FnOnce(&mut Batch, &Obj, Slot, Option<Atom>) -> Handle,
    ) {
        let actual;
        let (target, slot, field) = if target.ty().brief(slot).has(flag::ALIAS)
            && let Some(Alias { obj, slot: Some(at), field: part }) = target.alias(slot)
        {
            let Some(o) = obj.upgrade() else { return };
            actual = o;
            (&actual, at, part.or(field))
        } else {
            (target, slot, field)
        };
        let b = make(&mut self.batch, target, slot, field);
        target.bind_handle(slot, field, b.clone());
        self.queue(target, slot, Pending::Local(b));
    }

    fn queue(&mut self, target: &Obj, slot: Slot, b: Pending) {
        if target.ty().brief(slot).has(flag::BINDABLE) {
            self.bindable.push(b);
        } else {
            self.bindings.push(b);
        }
    }

    fn set(target: &Obj, slot: Slot, field: Option<Atom>, value: Value) -> R<()> {
        target.unbind(slot, field);
        match field {
            Some(f) => target.write_field(slot, f, value)?,
            None if matches!(value, Value::Undefined) => target.write(slot, Value::Undefined)?,
            None => target.set(slot, value),
        }
        Ok(())
    }

    fn step(&mut self, doc: &Doc, level: &Level<'_>, target: &Obj, s: &Step) -> R<()> {
        let ctx = level.ctx;
        if let StepKind::Object { slot, object, .. } | StepKind::Append { slot, object } = s.kind
            && target.ty().brief(slot).has(flag::DEFER_CHILDREN)
        {
            // An id anywhere inside the declaration must be available to
            // other bindings in this component before completion.
            let range = object..doc.unit().end_of(object);
            if !doc.ids(doc.unit().component_of(object)).iter().any(|(_, id)| range.contains(id)) {
                target.defer_child(slot, ctx, object);
                return Ok(());
            }
        }
        match &s.kind {
            // What can't be reset says so in its turn among the bindings.
            StepKind::Set { slot, field, value: Initial::Undefined }
                if field.is_some()
                    || !target.ty().props[*slot].has(flag::RESET)
                        && !matches!(target.ty().props[*slot].ty, PropTy::Native(Ty::Var)) =>
            {
                let source = Source::Undefined(doc.url().clone(), s.pos);
                self.bind(target, *slot, *field, |_, o, at, field| Handle::One(Binding::new(o, at, field, source)));
            }
            StepKind::Set { slot, field, value } => Self::set(target, *slot, *field, value.value())?,
            StepKind::Bind { slot, code } => {
                if let Some(node) = code.shared() {
                    target.bind_shared(node);
                    self.queue(target, *slot, Pending::Shared(target.downgrade(), node.clone()));
                    return Ok(());
                }
                self.bind(target, *slot, code.field, |batch, o, at, field| {
                    batch.linked(o, at, field, level.scope(), code)
                });
            }
            StepKind::Translate { slot, field, text } => {
                let source = translate(&self.engine, text);
                self.bind(target, *slot, *field, |_, o, at, field| Handle::One(Binding::new(o, at, field, source)));
            }
            StepKind::Handle { signal, func } => {
                target.connect_code(*signal, level.scope(), *func);
            }
            StepKind::Object { slot, object, delayed: true } => {
                let recipe = Recipe::Part { doc: doc.clone(), object: *object, ctx: ctx.clone() };
                let (engine, owner) = (self.engine.downgrade(), target.downgrade());
                let slot = *slot;
                target.unbind(slot, None);
                target.delay(slot, move || {
                    let (Some(engine), Some(owner)) = (engine.upgrade(), owner.upgrade()) else { return };
                    // It is in its place before its bindings run.
                    let made = Self::start(&engine, &recipe, Some(&owner), None, None).and_then(|m| {
                        owner.set(slot, m.root().clone());
                        if owner.is_complete() {
                            m.finish().map(drop)
                        } else {
                            engine.finish_later(&owner, slot, m);
                            Ok(())
                        }
                    });
                    if let Err(e) = made {
                        engine.warn(&e);
                    }
                });
            }
            StepKind::Object { slot, object, .. } => {
                let o = self.object(doc, *object, ctx, Some(target), false)?;
                target.unbind(*slot, None);
                target.set(*slot, o);
            }
            StepKind::Component { slot, object } => {
                let recipe = Recipe::Object { doc: doc.clone(), object: *object, ctx: ctx.clone() };
                if target.ty().brief(*slot).has(flag::COMPUTED) && target.take_component(*slot, &recipe) {
                    return Ok(());
                }
                let c = builtin::component(&self.engine, recipe, Some(target));
                if let PropTy::ListOf(_) | PropTy::Native(Ty::List(_)) = target.ty().props[*slot].ty {
                    append(target, *slot, &c);
                } else {
                    target.unbind(*slot, None);
                    target.set(*slot, c);
                }
            }
            StepKind::Body { object } => {
                builtin::set_recipe(target, Recipe::Object { doc: doc.clone(), object: *object, ctx: ctx.clone() });
            }
            StepKind::Resource { slot, object } => {
                let plan = doc.plan(*object)?;
                if let [Step { kind: StepKind::Body { object: body }, .. }] = &*plan.steps
                    && let Some(list) = target.component_list(*slot)
                {
                    list.reserve_component(ctx, plan.id, *body, *object);
                } else {
                    let o = self.object(doc, *object, ctx, Some(target), false)?;
                    append(target, *slot, &o);
                }
            }
            StepKind::Append { slot, object } => {
                let o = self.object(doc, *object, ctx, Some(target), false)?;
                append(target, *slot, &o);
            }
            StepKind::On { slot, object } => {
                let o = self.object(doc, *object, ctx, Some(target), false)?;
                if o.as_interceptor().is_none() {
                    let name = target.ty().props[*slot].name;
                    return Err(Error::new(format!("\"{}\" cannot operate on \"{name}\"", o.ty().name))
                        .at(doc.url(), doc.object_pos(*object)));
                }
                target.intercept(*slot, &o);
                if o.as_interceptor().is_some_and(|i| !i.is_source()) {
                    self.interceptors.push(o);
                }
            }
            StepKind::Id(id) => ctx.set_id(*id, target),
            StepKind::Group { slot, steps } => {
                target.make_part(*slot);
                if target.get(*slot).is_nullish() {
                    target.make_default(*slot);
                }
                let Value::Object(group) = target.get(*slot) else {
                    let name = target.ty().props[*slot].name;
                    return Err(Error::new(format!("Cannot set properties on {name} as it is null")));
                };
                for s in steps {
                    self.step(doc, level, &group, s)?;
                }
            }
            StepKind::Attached { class, steps } => {
                if target.ty().class.custom && steps.iter().all(|s| matches!(s.kind, StepKind::Handle { .. })) {
                    for s in steps {
                        let StepKind::Handle { signal, func } = s.kind else { unreachable!() };
                        let scope = level.scope();
                        if !target.take_attached_handler(class, signal, &Handler::Qml { scope: scope.clone(), func }) {
                            let new = target.attached_if(class).is_none() && !target.has_completed_handler();
                            let a = target.attached(class);
                            a.connect_code(signal, scope, func);
                            Self::hear_end(&a, ctx);
                            if new && std::ptr::eq(*class, &raw const builtin::COMPONENT_ATTACHED) {
                                self.attached.push(target.clone());
                            }
                        }
                    }
                    return Ok(());
                }
                if class.defer_handlers
                    && let [step] = &**steps
                    && let StepKind::Handle { signal, func } = step.kind
                    && target.keep_handler(class, signal, level.scope(), func)
                {
                    return Ok(());
                }
                let component = std::ptr::eq(*class, &raw const builtin::COMPONENT_ATTACHED);
                let new = component && target.attached_if(class).is_none();
                if new
                    && let [step] = &**steps
                    && let StepKind::Handle { signal, func } = step.kind
                    && signal == builtin::component_attached::COMPLETED
                    && target.keep_completed(level.scope(), func)
                {
                    self.attached.push(target.clone());
                    return Ok(());
                }
                if new && !target.has_completed_handler() {
                    self.attached.push(target.clone());
                }
                let a = target.attached(class);
                for s in steps {
                    self.step(doc, level, &a, s)?;
                }
                Self::hear_end(&a, ctx);
            }
            StepKind::Custom { name, value } => {
                let value = match &**value {
                    Custom::Value(v) => CustomValue::Value(v.clone()),
                    Custom::Script(func) => CustomValue::Script { scope: level.scope(), func: *func },
                    Custom::Translate(t) => CustomValue::Value(self.engine.translate(t)),
                    Custom::Object(i) => CustomValue::Object(self.object(doc, *i, ctx, Some(target), false)?),
                };
                target.give_custom(*name, value, s.pos);
            }
        }
        Ok(())
    }

    fn hear_end(a: &Obj, ctx: &Ctx) {
        if a.is_class(&builtin::COMPONENT_ATTACHED) && a.is_heard(builtin::component_attached::DESTRUCTION) {
            ctx.hears_end(a);
        }
    }

    /// Sets a property before the bindings run, as `createObject(parent, { x: 1 })`. The document's own binding on it
    /// goes.
    pub fn init(&mut self, slot: Slot, value: Value) -> R<()> {
        self.init_with(slot, |root| root.write(slot, value))
    }

    /// The same with another way to set it.
    pub fn init_with(&mut self, slot: Slot, f: impl FnOnce(&Obj) -> R<()>) -> R<()> {
        let root = self.root().clone();
        let (at, own) = Self::meant(&root, slot);
        if let Some(o) = at.upgrade() {
            o.unbind(own, None);
        }
        f(&root)?;
        self.supplied(slot);
        Ok(())
    }

    /// The root's property needs no value any more.
    pub(crate) fn supplied(&mut self, slot: Slot) {
        let (at, own) = Self::meant(self.root(), slot);
        self.required.retain(|(o, s, _)| !(at.is(o) && *s == own));
    }

    /// What an alias stands for.
    fn meant(root: &Obj, slot: Slot) -> (WeakObj, Slot) {
        match root.alias(slot) {
            Some(a) => (a.obj, a.slot.unwrap_or(slot)),
            None => (root.downgrade(), slot),
        }
    }

    /// Required properties of the root that nothing has set yet.
    pub fn missing(&self) -> Vec<Slot> {
        self.missing_slots().collect()
    }

    pub(crate) fn missing_slots(&self) -> impl Iterator<Item = Slot> + '_ {
        let root = self.root();
        self.required.iter().filter(move |(o, ..)| o == root).map(|(_, s, _)| *s)
    }

    /// All the root's direct requirements were bound to model roles. Nested
    /// objects still have to satisfy their own requirements.
    pub(crate) fn supply_roles(&mut self, row: &Obj, plan: &Rc<crate::models::delegates::Roles>) {
        let root = self.root.as_ref().unwrap();
        plan.install(root, row, &mut self.batch);
        self.required.retain(|(o, ..)| o != root);
    }

    /// Hides the names given as `extra` from the new objects' code: a delegate with required properties sees only those.
    pub fn hide_extra(&self) {
        if let Some(ctx) = self
            .root()
            .ctx()
            .into_iter()
            .chain(self.root().ctx().and_then(|c| c.parent().cloned()))
            .find(|c| c.extra().is_some())
        {
            ctx.set_extra(None);
        }
    }

    /// Whether every required property has a value.
    pub(crate) fn complete_enough(&self) -> bool {
        self.required.is_empty()
    }

    /// Between two calls of [`Self::go_on`] other trees may be made, and errors told.
    pub(crate) fn pause(&mut self) {
        if std::mem::take(&mut self.counted) {
            self.engine.making_ends();
        }
    }

    pub(crate) fn resume(&mut self) {
        if !std::mem::replace(&mut self.counted, true) {
            self.engine.making_starts();
        }
    }

    /// Runs the bindings and completes the objects.
    pub fn finish(mut self) -> R<Obj> {
        self.go_on(&|| true);
        self.end()
    }

    /// The same, where `refused` hears of an error before the object goes.
    pub fn finish_or(mut self, refused: impl FnOnce(Error)) -> Option<Obj> {
        self.go_on(&|| true);
        match self.complaint() {
            Some(e) => {
                refused(e);
                None
            }
            None => self.root.take(),
        }
    }

    /// Does the next things for as long as `more` says so. `true` when nothing is left.
    pub(crate) fn go_on(&mut self, more: &dyn Fn() -> bool) -> bool {
        let engine = self.engine.clone();
        let before = engine.assemble(false);
        let done = engine.untracked(|| {
            loop {
                if let Some(b) = self.bindings.pop() {
                    b.initialize();
                } else if let Some(b) = self.bindable.pop() {
                    b.initialize();
                } else if let Some(late) = self.late.pop() {
                    if let Err(e) = self.catch_up(late) {
                        engine.warn(&e);
                    }
                } else if let Some(o) = self.made.pop() {
                    if let Some(plan) = self.plan.take() {
                        // The caller can supply role bindings between assembly and completion.
                        plan.binding_count.set(self.batch.count);
                        if let Some(queues) = self.learn.take() {
                            plan.layout.borrow_mut().get_or_insert_with(|| {
                                crate::object::Layout::learn(
                                    self.made.iter().chain([&o]),
                                    queues,
                                    self.batch.input_count(),
                                )
                            });
                        }
                    }
                    o.mark_complete();
                } else if let Some(o) = self.interceptors.pop() {
                    if let Some(i) = o.as_interceptor() {
                        i.finalize();
                    }
                } else if let Some(a) = self.attached.pop() {
                    a.emit_completed();
                } else {
                    return true;
                }
                if !more() {
                    return false;
                }
            }
        });
        engine.assemble(before);
        done
    }

    pub(crate) fn end(mut self) -> R<Obj> {
        match self.complaint() {
            Some(e) => Err(e),
            None => self.root.take().ok_or_else(|| Error::new("Nothing was created")),
        }
    }

    /// Qt looks at the end only: until then everything runs as if nothing were missing.
    fn complaint(&mut self) -> Option<Error> {
        let missing = std::mem::take(&mut self.required);
        missing.into_iter().map(|(obj, slot, at)| Self::required_error(obj, slot, at)).reduce(Error::and)
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        // Set only when `finish` didn't run to its end.
        let Some(root) = self.root.take().or_else(|| self.made.first().cloned()) else {
            self.pause();
            return;
        };
        // What was never told that it is complete isn't told of its end.
        let silent: Vec<_> = self.attached.iter().filter_map(|o| o.attached_if(&builtin::COMPONENT_ATTACHED)).collect();
        self.engine.without_end_of(&silent, || root.destroy());
        self.engine.forget_parts();
        self.pause();
    }
}

fn link_alias(obj: &Obj, slot: Slot, ctx: &Ctx, path: &[Atom]) -> bool {
    let Some(target) = path.first().and_then(|id| ctx.id_named(*id)).flatten() else { return false };
    let Some(prop) = path.get(1) else {
        obj.set_alias(slot, Alias { obj: target.downgrade(), slot: None, field: None });
        return true;
    };
    let Some(Member::Prop(mut s)) = target.member_in(Some(ctx), *prop) else { return false };
    if s == slot && obj == &target {
        let Some(base) = (0..slot).rev().find(|&i| obj.ty().props[i].name == *prop) else { return false };
        s = base;
    }
    let mut target = target;
    let mut field = path.get(2).copied();
    if target.ty().brief(s).has(flag::ALIAS) {
        let Some(a) = target.alias(s) else { return false };
        let (Some(t), Some(at)) = (a.obj.upgrade(), a.slot) else {
            // An alias of an id: its property, or the object itself.
            let Some(t) = a.obj.upgrade() else { return false };
            let at = field.and_then(|f| t.ty().slot(f));
            obj.set_alias(slot, Alias { obj: t.downgrade(), slot: at, field: None });
            return true;
        };
        (target, s) = (t, at);
        field = a.field.or(field);
    }
    if let Some(f) = field
        && matches!(target.ty().props[s].ty, PropTy::Native(Ty::Group(_)))
        && let Value::Object(group) = target.get(s)
    {
        let Some(at) = group.ty().slot(f) else { return false };
        obj.set_alias(slot, Alias { obj: group.downgrade(), slot: Some(at), field: None });
        return true;
    }
    obj.set_alias(slot, Alias { obj: target.downgrade(), slot: Some(s), field });
    true
}

/// Adds an object to a list property.
pub fn append(target: &Obj, slot: Slot, item: &Obj) {
    if let Some(a) = target.alias(slot) {
        if let (Some(t), Some(s)) = (a.obj.upgrade(), a.slot) {
            append(&t, s, item);
        }
        return;
    }
    if target.take_append(slot, item) {
        return;
    }
    if let Value::List(l) = target.get(slot) {
        l.edit(|v| v.push(item.clone()));
        target.list_changed(slot);
    }
}

fn translate(engine: &Engine, t: &Translation) -> Source {
    let (engine, t) = (engine.downgrade(), t.clone());
    Source::Native(Box::new(move || engine.upgrade().map_or(Value::Undefined, |e| e.translate(&t))))
}
