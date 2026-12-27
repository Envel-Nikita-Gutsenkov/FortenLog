//! Universal analytics metric engine for custom dashboards.
//!
//! The engine works on an in-memory [`Dataset`] loaded from a project's SQLite
//! database. Every metric has an unambiguous definition and a verifiable formula
//! (see [`METRICS`]). All computations are pure functions so they can be covered
//! by automated tests without a database.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

mod catalog;
mod model;
mod helpers;
mod evaluate;

#[cfg(test)]
mod tests;

pub use catalog::*;
pub use model::*;
pub use helpers::*;
pub use evaluate::*;
