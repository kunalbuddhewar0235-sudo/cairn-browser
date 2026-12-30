//! Independent pure-Rust CSS engine: tokenization, parsing, selector matching,
//! specificity, cascade, inheritance, custom properties (`var()`), media queries,
//! pseudo-classes/elements, transforms, transitions/animations & computed styles.

#![forbid(unsafe_code)]

pub mod parser;
pub mod selector;
pub mod style;

pub use parser::{
    AtRule, Declaration, MediaQuery, Rule, Stylesheet, parse_inline_style, parse_stylesheet,
};
pub use selector::{
    Selector, Specificity, matches_selector, parse_selector_list, parse_simple_selector,
    specificity,
};
pub use style::{
    AlignItems, AnimationSpec, Color, ComputedStyle, Display, EdgeSizes, FlexDirection, FlexWrap,
    JustifyContent, Length, Overflow, Position, StyleMap, TextAlign, Transform2D, TransitionSpec,
    compute_styles, parse_color, parse_length, user_agent_stylesheet,
};
