pub mod abi;
pub mod config;
pub mod ipc;
pub mod session;
pub mod types;

pub mod proto {
    pub mod hazkey {
        include!(concat!(env!("OUT_DIR"), "/hazkey.rs"));

        pub mod commands {
            include!(concat!(env!("OUT_DIR"), "/hazkey.commands.rs"));
        }

        pub mod config {
            include!(concat!(env!("OUT_DIR"), "/hazkey.config.rs"));
        }
    }
}

pub use ipc::{HazkeyIpcClient, default_hazkey_socket_path};
pub use session::HazkeySessionPool;
