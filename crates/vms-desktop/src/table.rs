//! One macro for an enum whose values are described by the rows of a table, such as the pages.

/// `Section in PAGES: Page { Vehicle { .. } Map { .. } }` makes the enum, the table in the same
/// order and `row()`. The braces hold the fields of the row without its `id`, so no value can be
/// without a row.
macro_rules! table {
    ($(#[$about:meta])* $Id:ident in $ROWS:ident: $Row:ident {
        $($id:ident { $($field:tt)* })*
    }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $Id {
            $($id,)*
        }

        $(#[$about])*
        pub const $ROWS: &[$Row] = &[$($Row {
            id: $Id::$id,
            $($field)*
        },)*];

        impl $Id {
            pub fn row(self) -> &'static $Row {
                &$ROWS[self as usize]
            }
        }
    };
}
pub(crate) use table;
