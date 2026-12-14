#[derive(Debug, Clone, Copy)]
pub(super) struct ColumnShape {
    pub(super) name: &'static str,
    pub(super) nullability: Nullability,
}

impl ColumnShape {
    pub(super) const fn new(name: &'static str, nullability: Nullability) -> Self {
        Self { name, nullability }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Nullability {
    Any,
    NotNull,
}
