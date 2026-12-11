// A value whose type is a type parameter of a method (`fn map<R>(...)`). Methods of objects
// are called through trait objects, which cannot have type parameters, so such a method is
// compiled once and its `R` values travel in this box. `show` / `eq` / `cmp` are filled in
// when `R` has the bound that needs them.
#[derive(Clone)]
struct __Any {
    value: Rc<dyn std::any::Any>,
    show: fn(&__Any) -> String,
    eq: fn(&__Any, &__Any) -> bool,
    cmp: fn(&__Any, &__Any) -> std::cmp::Ordering,
}
impl __Any {
    fn of<T: 'static>(v: T) -> __Any {
        __Any {
            value: Rc::new(v),
            show: |_| unreachable!("no `Show` bound"),
            eq: |_, _| unreachable!("no `Eq` bound"),
            cmp: |_, _| unreachable!("no `Ord` bound"),
        }
    }
    fn with_show<T: __KlShow + 'static>(mut self) -> __Any {
        self.show = |v| v.get_ref::<T>().__show();
        self
    }
    fn with_eq<T: __KlEq + 'static>(mut self) -> __Any {
        self.eq = |a, b| a.get_ref::<T>().__eq(b.get_ref::<T>());
        self
    }
    fn with_ord<T: __KlOrd + 'static>(mut self) -> __Any {
        self.cmp = |a, b| a.get_ref::<T>().__cmp(b.get_ref::<T>());
        self
    }
    fn get_ref<T: 'static>(&self) -> &T {
        self.value.downcast_ref::<T>().expect("a value of the type it was boxed with")
    }
    fn get<T: Clone + 'static>(&self) -> T {
        self.get_ref::<T>().clone()
    }
}
impl __KlShow for __Any {
    fn __show(&self) -> String {
        (self.show)(self)
    }
}
impl __KlEq for __Any {
    fn __eq(&self, o: &Self) -> bool {
        (self.eq)(self, o)
    }
}
impl __KlOrd for __Any {
    fn __cmp(&self, o: &Self) -> std::cmp::Ordering {
        (self.cmp)(self, o)
    }
}
