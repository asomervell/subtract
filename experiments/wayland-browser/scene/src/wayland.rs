//! Generated bindings for submitting a display list with a Wayland commit.

#[cfg(feature = "wayland-client")]
pub mod client {
    //! Wayland application bindings.

    use wayland_client;
    use wayland_client::protocol::*;

    mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocol/subtract-scene-v1.xml");
    }

    use __interfaces::*;
    wayland_scanner::generate_client_code!("protocol/subtract-scene-v1.xml");
}

#[cfg(feature = "wayland-server")]
pub mod server {
    //! Wayland compositor bindings.

    use wayland_server;
    use wayland_server::protocol::*;

    mod __interfaces {
        use wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocol/subtract-scene-v1.xml");
    }

    use __interfaces::*;
    wayland_scanner::generate_server_code!("protocol/subtract-scene-v1.xml");
}
