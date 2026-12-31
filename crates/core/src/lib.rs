//! What the window, the agent and the service share: what happened, how it is told in one sentence,
//! how it is written down, and the settings a person makes. No Windows calls here, so all of it can be
//! tested anywhere.

pub mod i18n;
pub use i18n::{Lang, te, tf, tr};

pub mod fakepc;
mod place;
mod programs;
mod record;
mod refusal;
mod settings;
mod text;
mod trusted;
mod words;

pub use place::*;
pub use programs::*;
pub use record::*;
pub use refusal::*;
pub use settings::*;
pub use text::*;
pub use trusted::*;
pub use words::*;
