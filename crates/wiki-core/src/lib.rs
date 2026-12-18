//! Platform-neutral domain logic over `wiki_model` articles.
//!
//! Version-specific article evidence handles (`evidence`), offline availability
//! policy (`offline_availability`) and relocatable reading positions
//! (`soft_anchor`).

pub mod evidence;
pub mod offline_availability;
pub mod soft_anchor;
