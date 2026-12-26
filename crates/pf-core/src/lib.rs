//! Headless simulation of Puzzle Factory machines.
//!
//! The crate knows nothing about rendering, audio or windows. It provides:
//!
//! * [`part`]: the catalogue of machine parts and their static properties;
//! * [`level`]: the JSON level format, goals and validation;
//! * [`shape`]: the physical shape and working points of every part;
//! * [`edit`]: placement rules used while building;
//! * [`sim`]: the deterministic fixed-step simulation.
//!
//! World units are metres, `x` points right and `y` up.

pub mod edit;
pub mod level;
mod math;
pub mod part;
mod route;
pub mod shape;
pub mod sim;

pub use level::{
    Goal, GoalProblem, Level, LevelError, LevelProblem, LevelText, Link, LinkKind, Machine, Placed,
    SocketRef, StockItem, StockKind,
};
pub use part::{Category, PartDef, PartId, PartKind, Socket, SocketKind};
pub use shape::Shape;
pub use sim::{LightBeam, LinkView, PartView, Sim, SimEvent};
