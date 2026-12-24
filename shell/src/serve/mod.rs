//! What other devices reach: the phone remote, the web app and the library of the hosted server.
pub mod app;
#[cfg(debug_assertions)]
pub mod check;
pub mod crypt;
pub mod http;
mod media;
pub mod mine;
mod pair;
mod people;
mod phone;
mod provider;
pub mod store;
mod tls;
mod tv;
pub use phone::Phone;
