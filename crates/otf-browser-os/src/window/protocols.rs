//! What `wayland-scanner` makes of the files in `protocols/`.

#![allow(
    missing_docs,
    unused_imports,
    non_camel_case_types,
    non_upper_case_globals,
    clippy::all,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unimplemented,
    clippy::unreachable,
    clippy::allow_attributes_without_reason,
    reason = "made by wayland-scanner"
)]

macro_rules! protocol {
    ($name:ident, $path:literal $(, $uses:ident)*) => {
        pub mod $name {
            use wayland_client;
            use wayland_client::protocol::*;
            $(use super::$uses::*;)*

            pub mod __interfaces {
                use wayland_client::protocol::__interfaces::*;
                $(use super::super::$uses::__interfaces::*;)*
                wayland_scanner::generate_interfaces!($path);
            }
            use self::__interfaces::*;

            wayland_scanner::generate_client_code!($path);
        }
    };
}

protocol!(xdg_shell, "./protocols/xdg-shell.xml");
protocol!(viewporter, "./protocols/viewporter.xml");
protocol!(fractional_scale, "./protocols/fractional-scale-v1.xml");
protocol!(tablet, "./protocols/tablet-v2.xml");
protocol!(cursor_shape, "./protocols/cursor-shape-v1.xml", tablet);
protocol!(
    decoration,
    "./protocols/xdg-decoration-unstable-v1.xml",
    xdg_shell
);
