//! Arena-based DOM document tree, Shadow DOM, Custom Elements, MutationObserver,
//! ResizeObserver foundations, and HTML form constraint validation.

use std::collections::{HashMap, HashSet};

/// Stable handle into a `DomDocument` arena (avoids `Rc<RefCell<_>>` reference cycles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowMode {
    Open,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementData {
    pub tag: String,
    pub namespace: &'static str,
    pub attrs: Vec<(String, String)>,
    pub shadow_root: Option<NodeId>,
    pub custom_is: Option<String>,
    pub value: Option<String>,
    pub checked: Option<bool>,
    pub disabled: bool,
    pub validation_message: String,
}

impl ElementData {
    pub fn new(tag: impl Into<String>, attrs: Vec<(String, String)>) -> Self {
        let tag_low = tag.into().to_ascii_lowercase();
        let custom_is = attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("is"))
            .map(|(_, v)| v.clone());
        let disabled = attrs
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("disabled"));
        let checked = if tag_low == "input" {
            let t = attrs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("type"))
                .map(|(_, v)| v.to_ascii_lowercase())
                .unwrap_or_default();
            if t == "checkbox" || t == "radio" {
                Some(attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("checked")))
            } else {
                None
            }
        } else {
            None
        };
        let value = attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("value"))
            .map(|(_, v)| v.clone());
        Self {
            tag: tag_low,
            namespace: "http://www.w3.org/1999/xhtml",
            attrs,
            shadow_root: None,
            custom_is,
            value,
            checked,
            disabled,
            validation_message: String::new(),
        }
    }

    pub fn get_attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn has_attr(&self, name: &str) -> bool {
        self.get_attr(name).is_some()
    }

    pub fn set_attr(&mut self, name: &str, value: impl Into<String>) {
        let val = value.into();
        if name.eq_ignore_ascii_case("disabled") {
            self.disabled = true;
        } else if name.eq_ignore_ascii_case("value") {
            self.value = Some(val.clone());
        } else if name.eq_ignore_ascii_case("checked") {
            self.checked = Some(true);
        }
        if let Some(slot) = self
            .attrs
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
        {
            slot.1 = val;
        } else {
            self.attrs.push((name.to_ascii_lowercase(), val));
        }
    }

    pub fn remove_attr(&mut self, name: &str) -> bool {
        if name.eq_ignore_ascii_case("disabled") {
            self.disabled = false;
        } else if name.eq_ignore_ascii_case("checked") && self.checked.is_some() {
            self.checked = Some(false);
        }
        let before = self.attrs.len();
        self.attrs.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        before != self.attrs.len()
    }

    pub fn id(&self) -> Option<&str> {
        self.get_attr("id").filter(|s| !s.is_empty())
    }

    pub fn has_class(&self, cls: &str) -> bool {
        self.get_attr("class")
            .is_some_and(|list| list.split_whitespace().any(|c| c == cls))
    }

    pub fn classes(&self) -> Vec<&str> {
        self.get_attr("class")
            .map(|list| list.split_whitespace().collect())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeData {
    Document,
    DocumentType { name: String },
    DocumentFragment,
    Element(ElementData),
    Text(String),
    Comment(String),
    ShadowRoot { mode: ShadowMode, host: NodeId },
}

#[derive(Debug, Clone)]
pub struct Node {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub data: NodeData,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutationKind {
    ChildList,
    Attributes,
    CharacterData,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutationRecord {
    pub kind: MutationKind,
    pub target: NodeId,
    pub added_nodes: Vec<NodeId>,
    pub removed_nodes: Vec<NodeId>,
    pub attribute_name: Option<String>,
    pub old_value: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MutationObserverOptions {
    pub child_list: bool,
    pub attributes: bool,
    pub character_data: bool,
    pub subtree: bool,
    pub attribute_old_value: bool,
}

#[derive(Debug, Clone)]
struct ObserverSub {
    id: u64,
    target: NodeId,
    opts: MutationObserverOptions,
    queue: Vec<MutationRecord>,
}

#[derive(Debug, Default)]
pub struct MutationObserverRegistry {
    next_id: u64,
    subs: Vec<ObserverSub>,
}

impl MutationObserverRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            subs: Vec::new(),
        }
    }

    pub fn observe(&mut self, target: NodeId, opts: MutationObserverOptions) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.subs.push(ObserverSub {
            id,
            target,
            opts,
            queue: Vec::new(),
        });
        id
    }

    pub fn disconnect(&mut self, observer_id: u64) {
        self.subs.retain(|s| s.id != observer_id);
    }

    pub fn notify(&mut self, doc: &DomDocument, rec: &MutationRecord) {
        for sub in &mut self.subs {
            let kind_ok = match rec.kind {
                MutationKind::ChildList => sub.opts.child_list,
                MutationKind::Attributes => sub.opts.attributes,
                MutationKind::CharacterData => sub.opts.character_data,
            };
            if !kind_ok {
                continue;
            }
            let target_ok = rec.target == sub.target
                || (sub.opts.subtree && doc.is_descendant_of(rec.target, sub.target));
            if target_ok {
                let mut cloned = rec.clone();
                if !sub.opts.attribute_old_value {
                    cloned.old_value = None;
                }
                sub.queue.push(cloned);
            }
        }
    }

    pub fn take_records(&mut self, observer_id: u64) -> Vec<MutationRecord> {
        self.subs
            .iter_mut()
            .find(|s| s.id == observer_id)
            .map(|s| std::mem::take(&mut s.queue))
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResizeObserverEntry {
    pub target: NodeId,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Default)]
pub struct ResizeObserverRegistry {
    next_id: u64,
    watched: HashMap<u64, HashSet<NodeId>>,
    last_sizes: HashMap<NodeId, (f32, f32)>,
    pending: HashMap<u64, Vec<ResizeObserverEntry>>,
}

impl ResizeObserverRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create(&mut self) -> u64 {
        let id = self.next_id + 1;
        self.next_id = id;
        self.watched.insert(id, HashSet::new());
        id
    }

    pub fn observe(&mut self, id: u64, target: NodeId) {
        self.watched.entry(id).or_default().insert(target);
    }

    pub fn unobserve(&mut self, id: u64, target: NodeId) {
        if let Some(set) = self.watched.get_mut(&id) {
            set.remove(&target);
        }
    }

    pub fn disconnect(&mut self, id: u64) {
        self.watched.remove(&id);
        self.pending.remove(&id);
    }

    pub fn notify_size(&mut self, target: NodeId, width: f32, height: f32) {
        let changed = self
            .last_sizes
            .get(&target)
            .is_none_or(|&(pw, ph)| (pw - width).abs() > 0.25 || (ph - height).abs() > 0.25);
        if !changed {
            return;
        }
        self.last_sizes.insert(target, (width, height));
        for (&obs_id, targets) in &self.watched {
            if targets.contains(&target) {
                self.pending
                    .entry(obs_id)
                    .or_default()
                    .push(ResizeObserverEntry {
                        target,
                        width,
                        height,
                    });
            }
        }
    }

    pub fn take_entries(&mut self, id: u64) -> Vec<ResizeObserverEntry> {
        self.pending.remove(&id).unwrap_or_default()
    }
}

/// Custom Elements v1 registry foundation (`customElements.define/get`).
#[derive(Debug, Default)]
pub struct CustomElementRegistry {
    definitions: HashMap<String, String>,
    pub lifecycle_queue: Vec<(NodeId, &'static str)>,
}

impl CustomElementRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Valid HTML custom element names are lowercase ASCII, start with a-z, and contain a `-`.
    pub fn is_valid_name(name: &str) -> bool {
        if !name.contains('-') || name.len() < 3 {
            return false;
        }
        let mut chars = name.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        if !first.is_ascii_lowercase() {
            return false;
        }
        chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
    }

    pub fn define(&mut self, name: &str, ctor_label: impl Into<String>) -> Result<(), String> {
        if !Self::is_valid_name(name) {
            return Err(format!("invalid custom element name '{name}'"));
        }
        if self.definitions.contains_key(name) {
            return Err(format!("custom element '{name}' already defined"));
        }
        self.definitions.insert(name.to_string(), ctor_label.into());
        Ok(())
    }

    pub fn is_defined(&self, name: &str) -> bool {
        self.definitions.contains_key(name)
    }

    pub fn enqueue_connected(&mut self, id: NodeId) {
        self.lifecycle_queue.push((id, "connectedCallback"));
    }

    pub fn enqueue_disconnected(&mut self, id: NodeId) {
        self.lifecycle_queue.push((id, "disconnectedCallback"));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationState {
    pub valid: bool,
    pub message: String,
}

/// Arena-backed DOM document tree.
#[derive(Debug, Clone)]
pub struct DomDocument {
    nodes: Vec<Node>,
    pub root: NodeId,
    pub base_url: String,
    pub title_override: Option<String>,
    pub generation: u64,
    pub mutations: Vec<MutationRecord>,
}

impl Default for DomDocument {
    fn default() -> Self {
        Self::new()
    }
}

impl DomDocument {
    pub fn new() -> Self {
        let root = NodeId(0);
        Self {
            nodes: vec![Node {
                id: root,
                parent: None,
                children: Vec::new(),
                data: NodeData::Document,
            }],
            root,
            base_url: String::new(),
            title_override: None,
            generation: 1,
            mutations: Vec::new(),
        }
    }

    fn alloc(&mut self, data: NodeData) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            id,
            parent: None,
            children: Vec::new(),
            data,
        });
        id
    }

    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0)
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.0)
    }

    pub fn element(&self, id: NodeId) -> Option<&ElementData> {
        match &self.node(id)?.data {
            NodeData::Element(e) => Some(e),
            _ => None,
        }
    }

    pub fn element_mut(&mut self, id: NodeId) -> Option<&mut ElementData> {
        match &mut self.node_mut(id)?.data {
            NodeData::Element(e) => Some(e),
            _ => None,
        }
    }

    pub fn create_doctype(&mut self, name: impl Into<String>) -> NodeId {
        self.alloc(NodeData::DocumentType { name: name.into() })
    }

    pub fn create_fragment(&mut self) -> NodeId {
        self.alloc(NodeData::DocumentFragment)
    }

    pub fn create_element(
        &mut self,
        tag: impl Into<String>,
        attrs: Vec<(String, String)>,
    ) -> NodeId {
        self.alloc(NodeData::Element(ElementData::new(tag, attrs)))
    }

    pub fn create_text(&mut self, text: impl Into<String>) -> NodeId {
        self.alloc(NodeData::Text(text.into()))
    }

    pub fn create_comment(&mut self, text: impl Into<String>) -> NodeId {
        self.alloc(NodeData::Comment(text.into()))
    }

    pub fn attach_shadow(&mut self, host: NodeId, mode: ShadowMode) -> Option<NodeId> {
        if self.element(host)?.shadow_root.is_some() {
            return None;
        }
        let sr = self.alloc(NodeData::ShadowRoot { mode, host });
        if let Some(el) = self.element_mut(host) {
            el.shadow_root = Some(sr);
        }
        self.bump();
        Some(sr)
    }

    pub fn shadow_root(&self, host: NodeId) -> Option<NodeId> {
        self.element(host)?.shadow_root
    }

    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        if parent == child || self.is_descendant_of(parent, child) {
            return;
        }
        // Detach from previous parent if present.
        if let Some(old_parent) = self.nodes.get(child.0).and_then(|n| n.parent) {
            self.nodes[old_parent.0].children.retain(|&c| c != child);
        }
        // Expanding DocumentFragment moves its children into `parent`.
        if matches!(
            self.nodes.get(child.0).map(|n| &n.data),
            Some(NodeData::DocumentFragment)
        ) {
            let moved: Vec<NodeId> = std::mem::take(&mut self.nodes[child.0].children);
            for m in &moved {
                self.nodes[m.0].parent = Some(parent);
                self.nodes[parent.0].children.push(*m);
            }
            if !moved.is_empty() {
                self.mutations.push(MutationRecord {
                    kind: MutationKind::ChildList,
                    target: parent,
                    added_nodes: moved,
                    removed_nodes: Vec::new(),
                    attribute_name: None,
                    old_value: None,
                });
                self.bump();
            }
            return;
        }
        self.nodes[child.0].parent = Some(parent);
        self.nodes[parent.0].children.push(child);
        self.mutations.push(MutationRecord {
            kind: MutationKind::ChildList,
            target: parent,
            added_nodes: vec![child],
            removed_nodes: Vec::new(),
            attribute_name: None,
            old_value: None,
        });
        self.bump();
    }

    pub fn insert_before(&mut self, parent: NodeId, new_child: NodeId, ref_child: Option<NodeId>) {
        let Some(rc) = ref_child else {
            self.append_child(parent, new_child);
            return;
        };
        if parent == new_child || self.is_descendant_of(parent, new_child) {
            return;
        }
        if let Some(old_parent) = self.nodes.get(new_child.0).and_then(|n| n.parent) {
            self.nodes[old_parent.0]
                .children
                .retain(|&c| c != new_child);
        }
        let pos = self.nodes[parent.0]
            .children
            .iter()
            .position(|&c| c == rc)
            .unwrap_or(self.nodes[parent.0].children.len());
        self.nodes[new_child.0].parent = Some(parent);
        self.nodes[parent.0].children.insert(pos, new_child);
        self.mutations.push(MutationRecord {
            kind: MutationKind::ChildList,
            target: parent,
            added_nodes: vec![new_child],
            removed_nodes: Vec::new(),
            attribute_name: None,
            old_value: None,
        });
        self.bump();
    }

    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        let pos = self
            .nodes
            .get(parent.0)
            .and_then(|n| n.children.iter().position(|&c| c == child));
        let Some(idx) = pos else {
            return false;
        };
        self.nodes[parent.0].children.remove(idx);
        self.nodes[child.0].parent = None;
        self.mutations.push(MutationRecord {
            kind: MutationKind::ChildList,
            target: parent,
            added_nodes: Vec::new(),
            removed_nodes: vec![child],
            attribute_name: None,
            old_value: None,
        });
        self.bump();
        true
    }

    pub fn replace_child(&mut self, parent: NodeId, new_child: NodeId, old_child: NodeId) -> bool {
        let Some(pos) = self
            .nodes
            .get(parent.0)
            .and_then(|n| n.children.iter().position(|&c| c == old_child))
        else {
            return false;
        };
        if let Some(old_parent) = self.nodes.get(new_child.0).and_then(|n| n.parent) {
            self.nodes[old_parent.0]
                .children
                .retain(|&c| c != new_child);
        }
        self.nodes[old_child.0].parent = None;
        self.nodes[new_child.0].parent = Some(parent);
        self.nodes[parent.0].children[pos] = new_child;
        self.mutations.push(MutationRecord {
            kind: MutationKind::ChildList,
            target: parent,
            added_nodes: vec![new_child],
            removed_nodes: vec![old_child],
            attribute_name: None,
            old_value: None,
        });
        self.bump();
        true
    }

    pub fn set_attribute(&mut self, id: NodeId, name: &str, value: impl Into<String>) {
        let old = self
            .element(id)
            .and_then(|e| e.get_attr(name))
            .map(str::to_string);
        if let Some(el) = self.element_mut(id) {
            el.set_attr(name, value);
            self.mutations.push(MutationRecord {
                kind: MutationKind::Attributes,
                target: id,
                added_nodes: Vec::new(),
                removed_nodes: Vec::new(),
                attribute_name: Some(name.to_ascii_lowercase()),
                old_value: old,
            });
            self.bump();
        }
    }

    pub fn remove_attribute(&mut self, id: NodeId, name: &str) -> bool {
        let old = self
            .element(id)
            .and_then(|e| e.get_attr(name))
            .map(str::to_string);
        let removed = self.element_mut(id).is_some_and(|e| e.remove_attr(name));
        if removed {
            self.mutations.push(MutationRecord {
                kind: MutationKind::Attributes,
                target: id,
                added_nodes: Vec::new(),
                removed_nodes: Vec::new(),
                attribute_name: Some(name.to_ascii_lowercase()),
                old_value: old,
            });
            self.bump();
        }
        removed
    }

    pub fn append_text(&mut self, parent: NodeId, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(&last) = self.nodes[parent.0].children.last()
            && let NodeData::Text(existing) = &mut self.nodes[last.0].data
        {
            existing.push_str(text);
            self.bump();
            return;
        }
        let tid = self.create_text(text);
        self.append_child(parent, tid);
    }

    pub fn set_text_content(&mut self, id: NodeId, text: impl Into<String>) {
        let val = text.into();
        if let Some(node) = self.nodes.get_mut(id.0) {
            match &mut node.data {
                NodeData::Text(existing) => {
                    let old = existing.clone();
                    *existing = val;
                    self.mutations.push(MutationRecord {
                        kind: MutationKind::CharacterData,
                        target: id,
                        added_nodes: Vec::new(),
                        removed_nodes: Vec::new(),
                        attribute_name: None,
                        old_value: Some(old),
                    });
                    self.bump();
                }
                NodeData::Element(_) | NodeData::DocumentFragment | NodeData::ShadowRoot { .. } => {
                    let removed = std::mem::take(&mut node.children);
                    for r in &removed {
                        self.nodes[r.0].parent = None;
                    }
                    let mut added = Vec::new();
                    if !val.is_empty() {
                        let t = self.create_text(val);
                        self.nodes[t.0].parent = Some(id);
                        self.nodes[id.0].children.push(t);
                        added.push(t);
                    }
                    self.mutations.push(MutationRecord {
                        kind: MutationKind::ChildList,
                        target: id,
                        added_nodes: added,
                        removed_nodes: removed,
                        attribute_name: None,
                        old_value: None,
                    });
                    self.bump();
                }
                _ => {}
            }
        }
    }

    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.collect_text(id, &mut out);
        out
    }

    fn collect_text(&self, id: NodeId, out: &mut String) {
        let Some(node) = self.node(id) else {
            return;
        };
        match &node.data {
            NodeData::Text(t) => out.push_str(t),
            NodeData::Element(e) if matches!(e.tag.as_str(), "script" | "style") => {}
            _ => {
                for &child in &node.children {
                    self.collect_text(child, out);
                }
            }
        }
    }

    pub fn is_descendant_of(&self, node: NodeId, ancestor: NodeId) -> bool {
        let mut cur = self.node(node).and_then(|n| n.parent);
        while let Some(p) = cur {
            if p == ancestor {
                return true;
            }
            cur = self.node(p).and_then(|n| n.parent);
        }
        false
    }

    pub fn descendants(&self, root: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if id != root {
                out.push(id);
            }
            if let Some(node) = self.node(id) {
                for &c in node.children.iter().rev() {
                    stack.push(c);
                }
            }
        }
        out
    }

    pub fn get_element_by_id(&self, target_id: &str) -> Option<NodeId> {
        self.descendants(self.root)
            .into_iter()
            .find(|&id| self.element(id).and_then(ElementData::id) == Some(target_id))
    }

    pub fn get_elements_by_tag_name(&self, tag: &str) -> Vec<NodeId> {
        let want = tag.to_ascii_lowercase();
        let all = want == "*";
        self.descendants(self.root)
            .into_iter()
            .filter(|&id| self.element(id).is_some_and(|e| all || e.tag == want))
            .collect()
    }

    pub fn get_elements_by_class_name(&self, cls: &str) -> Vec<NodeId> {
        let wants: Vec<&str> = cls.split_whitespace().collect();
        if wants.is_empty() {
            return Vec::new();
        }
        self.descendants(self.root)
            .into_iter()
            .filter(|&id| {
                self.element(id)
                    .is_some_and(|e| wants.iter().all(|c| e.has_class(c)))
            })
            .collect()
    }

    pub fn document_element(&self) -> Option<NodeId> {
        self.node(self.root)?
            .children
            .iter()
            .copied()
            .find(|&id| self.element(id).is_some_and(|e| e.tag == "html"))
            .or_else(|| {
                self.node(self.root)?
                    .children
                    .iter()
                    .copied()
                    .find(|&id| self.element(id).is_some())
            })
    }

    pub fn head(&self) -> Option<NodeId> {
        self.get_elements_by_tag_name("head").into_iter().next()
    }

    pub fn body(&self) -> Option<NodeId> {
        self.get_elements_by_tag_name("body").into_iter().next()
    }

    pub fn title(&self) -> String {
        if let Some(t) = &self.title_override {
            return t.clone();
        }
        self.get_elements_by_tag_name("title")
            .into_iter()
            .next()
            .map(|id| self.text_content(id).trim().to_string())
            .unwrap_or_default()
    }

    pub fn drain_mutations(&mut self) -> Vec<MutationRecord> {
        std::mem::take(&mut self.mutations)
    }

    /// Flush recorded mutations into a `MutationObserverRegistry`.
    pub fn flush_observers(&mut self, registry: &mut MutationObserverRegistry) {
        let recs = self.drain_mutations();
        for rec in &recs {
            registry.notify(self, rec);
        }
    }

    /// HTML5 constraint validation foundation for `<input>`, `<textarea>`, `<select>`.
    pub fn check_validity(&self, id: NodeId) -> ValidationState {
        let Some(el) = self.element(id) else {
            return ValidationState {
                valid: true,
                message: String::new(),
            };
        };
        if el.disabled || !matches!(el.tag.as_str(), "input" | "textarea" | "select") {
            return ValidationState {
                valid: true,
                message: String::new(),
            };
        }
        let val = el.value.as_deref().unwrap_or("");
        let input_type = el
            .get_attr("type")
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "text".to_string());

        if el.has_attr("required") {
            if matches!(input_type.as_str(), "checkbox" | "radio") {
                if !el.checked.unwrap_or(false) {
                    return ValidationState {
                        valid: false,
                        message: "Please check this box if you want to proceed.".to_string(),
                    };
                }
            } else if val.trim().is_empty() {
                return ValidationState {
                    valid: false,
                    message: "Please fill out this field.".to_string(),
                };
            }
        }
        if !val.is_empty() {
            if input_type == "email" {
                let ok = val.split_once('@').is_some_and(|(l, r)| {
                    !l.is_empty() && r.contains('.') && !r.starts_with('.') && !r.ends_with('.')
                });
                if !ok {
                    return ValidationState {
                        valid: false,
                        message: "Please enter a valid email address.".to_string(),
                    };
                }
            } else if input_type == "url" {
                if !val.starts_with("http://") && !val.starts_with("https://") {
                    return ValidationState {
                        valid: false,
                        message: "Please enter a URL starting with http:// or https://."
                            .to_string(),
                    };
                }
            } else if input_type == "number" {
                let Ok(n) = val.parse::<f64>() else {
                    return ValidationState {
                        valid: false,
                        message: "Please enter a number.".to_string(),
                    };
                };
                if let Some(min_s) = el.get_attr("min").and_then(|s| s.parse::<f64>().ok())
                    && n < min_s
                {
                    return ValidationState {
                        valid: false,
                        message: format!("Value must be greater than or equal to {min_s}."),
                    };
                }
                if let Some(max_s) = el.get_attr("max").and_then(|s| s.parse::<f64>().ok())
                    && n > max_s
                {
                    return ValidationState {
                        valid: false,
                        message: format!("Value must be less than or equal to {max_s}."),
                    };
                }
            }
            if let Some(minlen) = el
                .get_attr("minlength")
                .and_then(|s| s.parse::<usize>().ok())
                && val.chars().count() < minlen
            {
                return ValidationState {
                    valid: false,
                    message: format!("Please lengthen this text to {minlen} characters or more."),
                };
            }
            if let Some(maxlen) = el
                .get_attr("maxlength")
                .and_then(|s| s.parse::<usize>().ok())
                && val.chars().count() > maxlen
            {
                return ValidationState {
                    valid: false,
                    message: format!("Please shorten this text to {maxlen} characters or fewer."),
                };
            }
        }
        ValidationState {
            valid: true,
            message: String::new(),
        }
    }

    /// Collect `(name, value)` pairs from named enabled controls inside a `<form>`.
    pub fn form_data(&self, form_id: NodeId) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for id in self.descendants(form_id) {
            let Some(el) = self.element(id) else {
                continue;
            };
            if el.disabled || !matches!(el.tag.as_str(), "input" | "textarea" | "select") {
                continue;
            }
            let Some(name) = el.get_attr("name").filter(|n| !n.is_empty()) else {
                continue;
            };
            let t = el
                .get_attr("type")
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(t.as_str(), "checkbox" | "radio") {
                if el.checked.unwrap_or(false) {
                    out.push((
                        name.to_string(),
                        el.value.clone().unwrap_or_else(|| "on".to_string()),
                    ));
                }
            } else {
                out.push((
                    name.to_string(),
                    el.value.clone().unwrap_or_else(|| self.text_content(id)),
                ));
            }
        }
        out
    }
}
