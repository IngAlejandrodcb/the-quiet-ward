//! Furniture, fittings, debris and figures. Each function returns a `Mesh` in local space, standing on y = 0.
pub mod debris;
pub mod figures;
pub mod fittings;
pub mod furniture;
pub mod plants;

/// Every previewable prop.
pub fn all() -> Vec<(&'static str, fn() -> crate::Mesh)> {
    [furniture::LIST, fittings::LIST, debris::LIST, plants::LIST, figures::LIST].concat()
}
