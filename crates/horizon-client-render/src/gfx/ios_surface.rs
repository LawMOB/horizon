//! The size a surface is configured with.

/// The drawable fills the render view. Vendored winit reports its full bounds
/// on iOS too, including the notch/home-bar areas; an outer screen size can
/// differ from the view after an orientation or window-size change.
pub(super) fn surface_size(window: &winit::window::Window) -> winit::dpi::PhysicalSize<u32> {
    window.inner_size()
}
