use std::marker::PhantomData;

use dux_engine::{Atom, Engine, Error, Obj, Slot, WeakObj, types::PropTy};

use super::Property;

#[cold]
fn problem(owner: &Obj, name: &str, why: &str) -> Error {
    let ty = owner.ty();
    let error = Error::new(format!("{}.{} {why}", ty.name, name));
    let mut root = None;
    for level in std::iter::successors(Some(&**ty), |t| t.base.as_deref()) {
        let Some((doc, index)) = &level.object else { continue };
        root.get_or_insert((doc, *index));
        if let Some(object) = doc.unit().object(*index)
            && let Some(p) = object.properties.iter().find(|p| *p.name == *name)
        {
            return error.at(doc.url(), p.pos);
        }
    }
    match root {
        Some((doc, i)) => error.at(doc.url(), doc.object_pos(i)),
        None => error,
    }
}

pub fn singleton(engine: &Engine, url: &str) -> Result<Obj, Error> {
    let ty = engine.load(url).map_err(|errors| {
        errors.into_iter().reduce(Error::and).unwrap_or_else(|| Error::new(format!("Cannot load {url}")))
    })?;
    if !ty.singleton {
        let mut error = Error::new(format!("{url} is not a singleton"));
        if let Some((doc, index)) = &ty.object {
            error = error.at(doc.url(), doc.object_pos(*index));
        }
        return Err(error);
    }
    engine.singleton(&ty)
}

pub struct QmlProperty<T> {
    owner: WeakObj,
    slot: Slot,
    value: PhantomData<T>,
}

impl<T: Property> QmlProperty<T> {
    pub fn bind(owner: &Obj, name: &str) -> Result<Self, Error> {
        let ty = owner.ty();
        let slot = ty.slot(Atom::new(name)).ok_or_else(|| problem(owner, name, "is missing"))?;
        let actual = ty.props[slot].ty;
        if actual != PropTy::Native(T::TYPE) {
            return Err(problem(owner, name, &format!("expected {:?}, found {actual:?}", T::TYPE)));
        }
        Ok(Self { owner: owner.downgrade(), slot, value: PhantomData })
    }

    fn owner(&self) -> Result<Obj, Error> {
        self.owner.upgrade().filter(|o| !o.is_ending()).ok_or_else(|| Error::new("QML object has gone away"))
    }

    pub fn read(&self) -> Result<T, Error> {
        Ok(T::read(&self.owner()?.read(self.slot)))
    }

    pub fn assign(&self, value: T) -> Result<(), Error> {
        self.owner()?.assign(self.slot, value.value())
    }
}
