//! W3C-style event object, listener registry, and 3-phase dispatch path construction.

use crate::node::{DomDocument, NodeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventPhase {
    None = 0,
    Capturing = 1,
    AtTarget = 2,
    Bubbling = 3,
}

#[derive(Debug, Clone)]
pub struct DomEvent {
    pub event_type: String,
    pub target: NodeId,
    pub current_target: Option<NodeId>,
    pub phase: EventPhase,
    pub bubbles: bool,
    pub cancelable: bool,
    pub composed: bool,
    pub default_prevented: bool,
    pub propagation_stopped: bool,
    pub immediate_propagation_stopped: bool,
    pub detail: String,
}

impl DomEvent {
    pub fn new(
        event_type: impl Into<String>,
        target: NodeId,
        bubbles: bool,
        cancelable: bool,
    ) -> Self {
        Self {
            event_type: event_type.into(),
            target,
            current_target: None,
            phase: EventPhase::None,
            bubbles,
            cancelable,
            composed: false,
            default_prevented: false,
            propagation_stopped: false,
            immediate_propagation_stopped: false,
            detail: String::new(),
        }
    }

    pub fn prevent_default(&mut self) {
        if self.cancelable {
            self.default_prevented = true;
        }
    }

    pub fn stop_propagation(&mut self) {
        self.propagation_stopped = true;
    }

    pub fn stop_immediate_propagation(&mut self) {
        self.propagation_stopped = true;
        self.immediate_propagation_stopped = true;
    }
}

#[derive(Debug, Clone)]
pub struct EventListener {
    pub id: u64,
    pub target: NodeId,
    pub event_type: String,
    pub capture: bool,
    pub once: bool,
    pub callback_id: u64,
}

#[derive(Debug, Default)]
pub struct EventRegistry {
    next_id: u64,
    listeners: Vec<EventListener>,
}

impl EventRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            listeners: Vec::new(),
        }
    }

    pub fn add_event_listener(
        &mut self,
        target: NodeId,
        event_type: impl Into<String>,
        capture: bool,
        once: bool,
        callback_id: u64,
    ) -> u64 {
        let et = event_type.into();
        if let Some(existing) = self.listeners.iter().find(|l| {
            l.target == target
                && l.event_type == et
                && l.capture == capture
                && l.callback_id == callback_id
        }) {
            return existing.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.listeners.push(EventListener {
            id,
            target,
            event_type: et,
            capture,
            once,
            callback_id,
        });
        id
    }

    pub fn remove_event_listener(
        &mut self,
        target: NodeId,
        event_type: &str,
        capture: bool,
        callback_id: u64,
    ) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|l| {
            !(l.target == target
                && l.event_type == event_type
                && l.capture == capture
                && l.callback_id == callback_id)
        });
        before != self.listeners.len()
    }

    pub fn remove_by_id(&mut self, listener_id: u64) -> bool {
        let before = self.listeners.len();
        self.listeners.retain(|l| l.id != listener_id);
        before != self.listeners.len()
    }

    pub fn listeners_for(
        &self,
        target: NodeId,
        event_type: &str,
        capture: bool,
    ) -> Vec<EventListener> {
        self.listeners
            .iter()
            .filter(|l| l.target == target && l.event_type == event_type && l.capture == capture)
            .cloned()
            .collect()
    }

    /// Build the DOM propagation chain `[target, parent, ..., root]`, stopping at non-composed shadow roots.
    pub fn propagation_path(doc: &DomDocument, event: &DomEvent) -> Vec<NodeId> {
        let mut path = Vec::new();
        let mut cur = Some(event.target);
        while let Some(id) = cur {
            path.push(id);
            let node = match doc.node(id) {
                Some(n) => n,
                None => break,
            };
            if let crate::node::NodeData::ShadowRoot { host, .. } = &node.data {
                if event.composed {
                    cur = Some(*host);
                } else {
                    break;
                }
            } else {
                cur = node.parent;
            }
        }
        path
    }

    /// Dispatch `event` through capturing, at-target, and bubbling phases invoking `handler`.
    /// Returns `!event.default_prevented`.
    pub fn dispatch<F>(&mut self, doc: &DomDocument, event: &mut DomEvent, mut handler: F) -> bool
    where
        F: FnMut(&mut DomEvent, u64),
    {
        let path = Self::propagation_path(doc, event);
        if path.is_empty() {
            return true;
        }
        let mut consumed_once = Vec::new();

        // 1. Capturing phase: root -> target parent
        event.phase = EventPhase::Capturing;
        for &node_id in path.iter().skip(1).rev() {
            if event.propagation_stopped {
                break;
            }
            event.current_target = Some(node_id);
            let matches = self.listeners_for(node_id, &event.event_type, true);
            for l in matches {
                if event.immediate_propagation_stopped {
                    break;
                }
                if l.once {
                    consumed_once.push(l.id);
                }
                handler(event, l.callback_id);
            }
        }

        // 2. At-target phase
        if !event.propagation_stopped {
            let target = path[0];
            event.phase = EventPhase::AtTarget;
            event.current_target = Some(target);
            let mut target_listeners: Vec<EventListener> = self
                .listeners
                .iter()
                .filter(|l| l.target == target && l.event_type == event.event_type)
                .cloned()
                .collect();
            target_listeners.sort_by_key(|l| l.id);
            for l in target_listeners {
                if event.immediate_propagation_stopped {
                    break;
                }
                if l.once {
                    consumed_once.push(l.id);
                }
                handler(event, l.callback_id);
            }
        }

        // 3. Bubbling phase: target parent -> root
        if event.bubbles && !event.propagation_stopped {
            event.phase = EventPhase::Bubbling;
            for &node_id in path.iter().skip(1) {
                if event.propagation_stopped {
                    break;
                }
                event.current_target = Some(node_id);
                let matches = self.listeners_for(node_id, &event.event_type, false);
                for l in matches {
                    if event.immediate_propagation_stopped {
                        break;
                    }
                    if l.once {
                        consumed_once.push(l.id);
                    }
                    handler(event, l.callback_id);
                }
            }
        }

        event.phase = EventPhase::None;
        event.current_target = None;
        for lid in consumed_once {
            self.remove_by_id(lid);
        }
        !event.default_prevented
    }
}
