//! Extensible device and vendor profile registry.
//!
//! Adding support for a new hardware device requires only implementing
//! `system_core::DeviceProfile` and registering it in `DeviceRegistry`.

pub mod aula_f87;
pub mod gamepower_ultima;
pub mod registry;

pub use aula_f87::AulaKeyboardProfile;
pub use gamepower_ultima::GamepowerUltimaProfile;
pub use registry::DeviceRegistry;
