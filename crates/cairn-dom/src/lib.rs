//! Independent pure-Rust HTML5 tokenizer, tree builder, DOM arena, events,
//! forms & validation, Shadow DOM, Custom Elements, and observer foundations.

#![forbid(unsafe_code)]

pub mod entities;
pub mod events;
pub mod html5;
pub mod node;

pub use events::{DomEvent, EventListener, EventPhase, EventRegistry};
pub use html5::{parse_html, parse_html_fragment, ParsedDocument, ScriptTag};
pub use node::{
    CustomElementRegistry, DomDocument, ElementData, MutationKind, MutationObserverOptions,
    MutationObserverRegistry, MutationRecord, Node, NodeData, NodeId, ResizeObserverEntry,
    ResizeObserverRegistry, ShadowMode, ValidationState,
};
