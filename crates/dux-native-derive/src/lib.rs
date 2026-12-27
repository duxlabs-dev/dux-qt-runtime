use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use syn::ext::IdentExt;
use syn::{Data, DeriveInput, Error, Fields, FnArg, Ident, Pat, Result, Signature, Type, parse_macro_input};

#[proc_macro_derive(QmlObject, attributes(qml))]
pub fn object(input: TokenStream) -> TokenStream {
    expand(parse_macro_input!(input), Kind::Object).unwrap_or_else(Error::into_compile_error).into()
}

#[proc_macro_derive(QmlView, attributes(qml))]
pub fn view(input: TokenStream) -> TokenStream {
    expand(parse_macro_input!(input), Kind::View).unwrap_or_else(Error::into_compile_error).into()
}

#[proc_macro_derive(QmlRow, attributes(qml))]
pub fn row(input: TokenStream) -> TokenStream {
    expand(parse_macro_input!(input), Kind::Row).unwrap_or_else(Error::into_compile_error).into()
}

/// A view has these from Item, and one of its own would hide that.
const TAKEN: [&str; 45] = [
    "x",
    "y",
    "z",
    "width",
    "height",
    "implicitWidth",
    "implicitHeight",
    "opacity",
    "visible",
    "enabled",
    "scale",
    "rotation",
    "parent",
    "children",
    "data",
    "resources",
    "palette",
    "visibleChildren",
    "states",
    "transitions",
    "state",
    "childrenRect",
    "anchors",
    "left",
    "right",
    "horizontalCenter",
    "top",
    "bottom",
    "verticalCenter",
    "baseline",
    "baselineOffset",
    "clip",
    "focus",
    "activeFocus",
    "activeFocusOnTab",
    "focusPolicy",
    "transformOrigin",
    "transformOriginPoint",
    "transform",
    "smooth",
    "antialiasing",
    "containmentMask",
    "mutabilityGroup",
    "layer",
    "objectName",
];

#[derive(PartialEq)]
enum Kind {
    Object,
    View,
    Row,
}

fn camel(id: &Ident) -> String {
    let mut upper = false;
    let mut out = String::new();
    for c in id.unraw().to_string().chars() {
        match c {
            '_' => upper = true,
            _ if upper => {
                out.push(c.to_ascii_uppercase());
                upper = false;
            }
            _ => out.push(c),
        }
    }
    out
}

fn expand(input: DeriveInput, kind: Kind) -> Result<Tokens> {
    let Data::Struct(data) = input.data else { return Err(Error::new_spanned(input.ident, "expected a struct")) };
    let Fields::Named(fields) = data.fields else {
        return Err(Error::new_spanned(input.ident, "expected named fields"));
    };
    let ty = &input.ident;
    let mut name = if kind == Kind::Row { format!("{ty}Model") } else { ty.to_string() };
    let mut signals = Vec::<Signature>::new();
    let mut methods = Vec::<Signature>::new();
    let mut snapshot = false;
    let mut button = false;
    let mut instant = false;
    let mut ticks = false;
    let mut helps = false;
    let mut notch = None;
    let mut bars = Vec::<syn::Expr>::new();
    let mut singleton = Tokens::new();
    for attr in input.attrs.iter().filter(|a| a.path().is_ident("qml")) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("name") {
                name = meta.value()?.parse::<syn::LitStr>()?.value();
            } else if meta.path.is_ident("singleton") && kind == Kind::Object {
                singleton = quote!(kind: Kind::Singleton;);
            } else if meta.path.is_ident("snapshot") && kind == Kind::View {
                snapshot = true;
            } else if meta.path.is_ident("snapshot_button") && kind == Kind::View {
                button = true;
            } else if meta.path.is_ident("instant") && kind == Kind::View {
                instant = true;
            } else if meta.path.is_ident("tick") && kind == Kind::View {
                ticks = true;
            } else if meta.path.is_ident("notch") && kind == Kind::View {
                notch = Some(meta.value()?.parse::<syn::Expr>()?);
            } else if meta.path.is_ident("scroll_bar") && kind == Kind::View {
                bars.push(meta.value()?.parse()?);
            } else if meta.path.is_ident("help") && kind == Kind::View {
                helps = true;
            } else if meta.path.is_ident("signal") {
                signals.push(meta.input.parse()?);
            } else if meta.path.is_ident("method") {
                methods.push(meta.input.parse()?);
            } else {
                let own = match kind {
                    Kind::Object => "singleton, ",
                    Kind::View => "snapshot, snapshot_button, instant, tick, notch, scroll_bar, help, ",
                    Kind::Row => "",
                };
                return Err(meta.error(format!("expected name, {own}signal fn or method fn")));
            }
            Ok(())
        })?;
    }
    if snapshot && button {
        return Err(Error::new_spanned(ty, "choose snapshot or snapshot_button"));
    }
    if ticks && (snapshot || button) {
        return Err(Error::new_spanned(ty, "tick requires a live view"));
    }
    if !bars.is_empty() && (snapshot || button) {
        return Err(Error::new_spanned(ty, "scroll_bar requires a live view"));
    }
    let api = quote!(::dux_qt_runtime::native);
    let engine = quote!(#api::engine);
    let class = format_ident!("__{}_CLASS", ty.to_string().to_uppercase());
    let slots = format_ident!("__{}_slots", ty.to_string().to_lowercase());
    let mut props = Tokens::new();
    let mut load = Tokens::new();
    let mut apply = Tokens::new();
    let mut update = Tokens::new();
    let mut roles = Vec::new();
    let mut read = Tokens::new();
    let mut changes = Tokens::new();
    let mut key = None;
    let mut events = None;
    let mut theme = None;
    for field in &fields.named {
        let id = field.ident.as_ref().unwrap();
        let ft = &field.ty;
        let slot = format_ident!("PROP_{}", id.unraw().to_string().to_uppercase());
        let mut label = camel(id);
        let mut local = false;
        let mut themed = false;
        let mut pictured = false;
        let mut follows = None;
        for attr in field.attrs.iter().filter(|a| a.path().is_ident("qml")) {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("name") {
                    label = meta.value()?.parse::<syn::LitStr>()?.value();
                } else if meta.path.is_ident("key") && kind == Kind::Row && key.is_none() {
                    key = Some((id, ft));
                } else if meta.path.is_ident("local") && kind == Kind::View {
                    if snapshot || button {
                        return Err(meta.error("snapshots cannot retain local state"));
                    }
                    local = true;
                } else if meta.path.is_ident("theme") && kind == Kind::View && theme.is_none() {
                    theme = Some((id, slot.clone()));
                    themed = true;
                } else if meta.path.is_ident("pictures") && kind == Kind::View {
                    pictured = true;
                } else if meta.path.is_ident("model") && kind == Kind::View && follows.is_none() {
                    follows = Some(quote!(#api::QmlModel::follow::<Self>(object, #slots::#slot)));
                } else if meta.path.is_ident("function") && kind == Kind::View && follows.is_none() {
                    follows = Some(quote!(#api::QmlFunction::new(object, #slots::#slot)));
                } else if meta.path.is_ident("events") && kind == Kind::View && events.is_none() {
                    events = Some(id);
                    local = true;
                } else {
                    return Err(meta.error("invalid or duplicate field attribute"));
                }
                Ok(())
            })?;
        }
        if pictured {
            load.extend(quote!(#id: #api::Pictures::new::<Self>(object),));
            continue;
        }
        if local {
            load.extend(quote!(#id: Default::default(),));
            continue;
        }
        if kind == Kind::View && TAKEN.contains(&&*label) {
            return Err(Error::new_spanned(id, format!("Item has a property `{label}`, choose another name")));
        }
        let held = if themed { Some(quote!(#api::theme_for(object, #slots::#slot))) } else { follows };
        if let Some(value) = held {
            props.extend(quote!(#slot #label: #engine::Ty::Var;));
            load.extend(quote!(#id: #value,));
            update.extend(quote!(#slots::#slot => self.#id = #value,));
            continue;
        }
        let convert = quote!(<#ft as #api::Property>);
        let value = quote!(#convert::read(&object.get(#slots::#slot)));
        props.extend(quote!(#slot #label: #convert::TYPE;));
        load.extend(quote!(#id: #value,));
        apply.extend(quote!((#slots::#slot, #convert::value(&self.#id)),));
        update.extend(quote!(#slots::#slot => self.#id = #value,));
        roles.push(label.clone());
        read.extend(quote!(#label => #convert::value(&self.#id),));
        changes.extend(quote! {
            if self.#id != old.#id {
                changed.push(#engine::Atom::new(#label));
            }
        });
    }
    let mut sigs = Tokens::new();
    let mut emit = Tokens::new();
    let mut calls = Tokens::new();
    for (signal, sig) in signals.iter().map(|s| (true, s)).chain(methods.iter().map(|m| (false, m))) {
        let id = &sig.ident;
        let label = camel(id);
        let mut params = Vec::new();
        let mut names = Vec::new();
        let mut args = Vec::new();
        let mut values = Vec::new();
        for (index, arg) in sig.inputs.iter().enumerate() {
            let FnArg::Typed(arg) = arg else { return Err(Error::new_spanned(arg, "omit the receiver")) };
            let Pat::Ident(pat) = &*arg.pat else { return Err(Error::new_spanned(arg, "expected a name")) };
            let param = &pat.ident;
            let t = &arg.ty;
            names.push(camel(param));
            params.push(quote!(#param: #t));
            args.push(quote!(<#t as #api::Property>::read(&arguments[#index])));
            values.push(quote!(<#t as #api::Property>::value(&#param)));
        }
        if signal {
            let slot = format_ident!("SIG_{}", id.unraw().to_string().to_uppercase());
            sigs.extend(quote!(#slot #label (#(#names),*);));
            let send = quote!(object.emit(#slots::#slot, &[#(#values),*]));
            emit.extend(match events {
                Some(out) => quote! {
                    pub fn #id(&mut self, #(#params),*) {
                        self.#out.push(move |object| #send);
                    }
                },
                None => quote! {
                    pub fn #id(object: &#engine::Obj, #(#params),*) {
                        #send;
                    }
                },
            });
            continue;
        }
        let n = args.len();
        let result: Type = match &sig.output {
            syn::ReturnType::Default => syn::parse_quote!(()),
            syn::ReturnType::Type(_, t) => *t.clone(),
        };
        let run = quote!(#ty::#id(object, #(#args),*));
        let run = match kind {
            Kind::View => quote!(#api::Mount::<#ty>::guard(object, || #run)),
            _ => run,
        };
        let invoke = quote!({
            let result: #result = #run;
            <#result as #api::Property>::value(&result)
        });
        calls.extend(quote! {
            #label => |object, arguments| {
                if arguments.len() != #n {
                    return Err(#engine::Error::new(concat!("wrong argument count for ", #label)));
                }
                Ok(#invoke)
            };
        });
    }
    let base = match kind {
        Kind::View => quote!(#api::ITEM),
        _ => quote!(#engine::builtin::QT_OBJECT),
    };
    let state = match kind {
        Kind::Object => quote!(),
        Kind::View => quote!(state: |_| #api::Mount::<#ty>::create();),
        Kind::Row => quote!(state: |_| ::std::rc::Rc::new(#api::Rows::<#ty>::default());),
    };
    let ahead = (kind == Kind::View).then(|| quote!(#api::ahead();));
    let mut extra = Tokens::new();
    if kind == Kind::Row {
        let Some((id, ft)) = key else { return Err(Error::new_spanned(ty, "mark one field #[qml(key)]")) };
        props = Tokens::new();
        extra.extend(quote! {
            impl #api::Row for #ty {
                type Key = #ft;
                fn key(&self) -> &Self::Key { &self.#id }
                fn roles() -> Vec<#engine::Atom> { vec![#(#engine::Atom::new(#roles)),*] }
                fn data(&self, role: #engine::Atom) -> #engine::Value {
                    match role.str().as_ref() {
                        #read
                        _ => #engine::Value::Undefined,
                    }
                }
                fn changed(&self, old: &Self) -> Vec<#engine::Atom> {
                    let mut changed = Vec::new();
                    #changes
                    changed
                }
            }
        });
    } else {
        extra.extend(quote! {
            impl #ty {
                pub fn from_qml(object: &#engine::Obj) -> Self { Self { #load } }
                pub fn apply(&self, object: &#engine::Obj) {
                    assert!(object.is_class(&#class));
                    object.set_together(&[#apply]);
                }
            }
        });
    }
    if kind == Kind::View {
        let appearance = theme.map(|(id, slot)| {
            quote! {
                const THEME: Option<#engine::Slot> = Some(#slots::#slot);
                fn dark(&self) -> bool { self.#id.dark }
                fn reduced_motion(&self) -> bool { self.#id.reduced_motion }
            }
        });
        if helps {
            sigs.extend(quote!(SIG_HELPED "helped" ("text", "x", "y", "width", "height");));
        }
        let help = helps.then(|| quote!(const HELP: Option<#engine::SigId> = Some(#slots::SIG_HELPED);));
        let tick = ticks.then(|| {
            quote! {
                const TICKS: bool = true;
                fn ticked(&mut self, tx: &mut #api::rune::Tx) -> bool { Self::tick(self, tx) }
            }
        });
        let notch = notch.map(|px| quote!(const NOTCH: f64 = #px;));
        let drain = events.map(|id| quote!(fn events(&mut self) -> #api::Events { ::std::mem::take(&mut self.#id) }));
        extra.extend(quote! {
            impl #api::View for #ty {
                const SNAPSHOT: bool = #snapshot;
                const SNAPSHOT_BUTTON: bool = #button;
                const INSTANT: bool = #instant;
                const SCROLL_BARS: &'static [&'static str] = &[#(#bars),*];
                #notch
                #tick
                fn new(object: &#engine::Obj) -> Self { Self::from_qml(object) }
                fn view(&self, cx: &mut #api::rune::Cx<Self>) -> #api::rune::El { self.render(cx) }
                fn changed(&mut self, object: &#engine::Obj, slot: #engine::Slot) {
                    match slot { #update _ => {} }
                }
                #help
                #appearance
                #drain
            }
        });
    }
    Ok(quote! {
        #engine::class! {
            #class #name: #base, mod #slots {
                #singleton
                #state
                props { #props }
                signals { #sigs }
                methods { #calls }
            }
        }
        impl #ty {
            pub fn register(engine: &#engine::Engine, module: &str) {
                #ahead
                engine.register(module, &[], &[(#name, &#class)]);
            }
            pub fn class() -> &'static #engine::Class { &#class }
            #emit
        }
        #extra
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_cannot_hide_what_item_has() {
        let error =
            |kind, field: Tokens| expand(syn::parse_quote!(struct Row { #field }), kind).err().map(|e| e.to_string());
        let hides = Some("Item has a property `implicitHeight`, choose another name".to_owned());
        assert_eq!(error(Kind::View, quote!(implicit_height: f32)), hides);
        assert!(error(Kind::View, quote!(clip: bool)).is_some());
        assert!(error(Kind::View, quote!(object_name: String)).is_some());
        assert_eq!(error(Kind::View, quote!(#[qml(name = "tall")] implicit_height: f32)), None);
        assert_eq!(error(Kind::Object, quote!(implicit_height: f32)), None);
        assert_eq!(error(Kind::View, quote!(#[qml(local)] width: f32)), None);
    }

    #[test]
    fn a_snapshot_cannot_tick() {
        let error = |input| expand(input, Kind::View).err().map(|e| e.to_string());
        let snapshot = error(syn::parse_quote!(
            #[qml(snapshot, tick)]
            struct Row {}
        ));
        assert_eq!(snapshot.as_deref(), Some("tick requires a live view"));
        assert_eq!(
            error(syn::parse_quote!(
                #[qml(tick)]
                struct Row {}
            )),
            None
        );
    }
    #[test]
    fn a_raw_name_is_the_name_without_its_mark() {
        let made = expand(
            syn::parse_quote!(
                #[qml(signal fn r#move(r#in: f32))]
                struct Row {
                    r#type: String,
                }
            ),
            Kind::Object,
        );
        let made = made.unwrap().to_string();
        for part in ["PROP_TYPE \"type\"", "SIG_MOVE \"move\" (\"in\")", "fn r#move"] {
            assert!(made.contains(part), "{part}: {made}");
        }
    }
}
