//! The room: everybody in it, the furniture, and how it is drawn. It knows nothing about windows.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod account_table;
pub mod alert_bubble;
pub mod bubble;
mod cast;
pub mod computer;
mod crew;
mod critters;
pub mod draw_order;
pub mod drinks;
pub mod dust;
pub mod failure;
pub mod figure;
pub mod figure_preview;
pub mod floor_plan;
pub mod ghost;
pub mod iso;
pub mod label;
pub mod lounge;
pub mod night;
mod merge;
mod paint;
pub mod path_finder;
mod goofs;
mod ninja;
mod smirk;
mod pips;
pub mod place;
mod robot;
pub mod scene_view;
pub mod shared_screen;
mod stride;
pub mod table_shape;
pub mod table_state;
pub mod together;
mod typing;
mod walk;
