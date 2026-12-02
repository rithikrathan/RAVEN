//! Persistence layer built on SQLite.
//!
//! A later task will add `DbHandle`, migrations, and content-addressed media
//! storage. All direct SQL stays inside this module tree.

pub mod repos;
