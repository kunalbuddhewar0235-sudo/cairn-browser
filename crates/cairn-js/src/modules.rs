//! Pure-Rust ES module loader graph for `boa_engine` 0.22.0.
//!
//! Resolves relative (`./`, `../`, `/`) and absolute `http(s)://` module specifiers,
//! enforces URL safety, caches parsed `Module` records for cycle safety and deduplication,
//! limits total graph size, supports pre-registered inline modules, and populates `import.meta.url`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::rc::Rc;

use boa_engine::module::{Module, ModuleLoader, ModuleRequest, Referrer};
use boa_engine::property::PropertyKey;
use boa_engine::{Context, JsNativeError, JsObject, JsResult, JsValue, Source, js_string};
use cairn_net::NetworkRequest;
use cairn_search::inspect_url_safety;
use cairn_search::url::ParsedUrl;

use crate::HostState;

const MAX_LOADED_MODULES: usize = 64;

pub struct CairnModuleLoader {
    host: Rc<RefCell<HostState>>,
    modules: RefCell<HashMap<String, Module>>,
    sources: RefCell<HashMap<String, String>>,
    allow_network: bool,
}

impl CairnModuleLoader {
    pub fn new(host: Rc<RefCell<HostState>>, allow_network: bool) -> Self {
        Self {
            host,
            modules: RefCell::new(HashMap::new()),
            sources: RefCell::new(HashMap::new()),
            allow_network,
        }
    }

    pub fn register_source(&self, specifier: impl Into<String>, code: impl Into<String>) {
        self.sources
            .borrow_mut()
            .insert(specifier.into(), code.into());
    }

    pub fn cache_module(&self, specifier: impl Into<String>, module: Module) {
        self.modules.borrow_mut().insert(specifier.into(), module);
    }

    fn resolve_specifier(&self, referrer: &Referrer, raw_spec: &str) -> Result<String, String> {
        let trimmed = raw_spec.trim();
        if trimmed.is_empty() {
            return Err("empty module specifier".to_string());
        }
        if self.sources.borrow().contains_key(trimmed)
            || self.modules.borrow().contains_key(trimmed)
        {
            return Ok(trimmed.to_string());
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return Ok(trimmed.to_string());
        }
        let base_str = referrer
            .path()
            .and_then(Path::to_str)
            .map(str::to_string)
            .unwrap_or_else(|| self.host.borrow().page_url.clone());

        if let Ok(base_url) = ParsedUrl::parse(&base_str)
            && let Some(resolved) = base_url.resolve(trimmed)
        {
            let canon = resolved.canonical();
            return Ok(canon);
        }

        // Virtual path resolution fallback for unit tests / inline pages.
        let base_dir = base_str.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let combined = if trimmed.starts_with('/') {
            trimmed.to_string()
        } else if base_dir.is_empty() {
            trimmed.trim_start_matches("./").to_string()
        } else {
            format!("{base_dir}/{}", trimmed.trim_start_matches("./"))
        };
        Ok(normalize_virtual_path(&combined))
    }

    fn fetch_source(&self, resolved: &str, referrer_url: &str) -> Result<String, String> {
        if let Some(src) = self.sources.borrow().get(resolved).cloned() {
            return Ok(src);
        }
        if !self.allow_network {
            return Err(format!(
                "module not registered and network disabled: {resolved}"
            ));
        }
        if !inspect_url_safety(resolved).safe_to_open {
            return Err(format!("blocked unsafe module URL: {resolved}"));
        }
        let mut h = self.host.borrow_mut();
        let net = h
            .network
            .as_mut()
            .ok_or_else(|| format!("network unavailable for module {resolved}"))?;
        let mut req = NetworkRequest::get(resolved);
        req.referrer = Some(referrer_url.to_string());
        req.is_top_level_nav = false;
        req.with_credentials = false;
        let resp = net.fetch(&req)?;
        if !(200..300).contains(&resp.status) {
            return Err(format!("HTTP {} fetching module {resolved}", resp.status));
        }
        Ok(resp.text_lossy())
    }
}

fn normalize_virtual_path(raw: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    if raw.starts_with('/') {
        format!("/{}", parts.join("/"))
    } else {
        parts.join("/")
    }
}

impl ModuleLoader for CairnModuleLoader {
    fn load_imported_module(
        self: Rc<Self>,
        referrer: Referrer,
        request: ModuleRequest,
        context: &RefCell<&mut Context>,
    ) -> impl Future<Output = JsResult<Module>> {
        let spec_str = request.specifier().to_std_string_escaped();
        let outcome: JsResult<Module> = (|| {
            let resolved = self
                .resolve_specifier(&referrer, &spec_str)
                .map_err(|e| JsNativeError::typ().with_message(e))?;
            if let Some(existing) = self.modules.borrow().get(&resolved).cloned() {
                return Ok(existing);
            }
            if self.modules.borrow().len() >= MAX_LOADED_MODULES {
                return Err(JsNativeError::range()
                    .with_message("ES module graph limit (64) exceeded")
                    .into());
            }
            let ref_url = self.host.borrow().page_url.clone();
            let code = self
                .fetch_source(&resolved, &ref_url)
                .map_err(|e| JsNativeError::typ().with_message(e))?;
            let path = Path::new(&resolved);
            let mut ctx = context.borrow_mut();
            let module = Module::parse(
                Source::from_bytes(code.as_bytes()).with_path(path),
                None,
                &mut ctx,
            )?;
            self.modules.borrow_mut().insert(resolved, module.clone());
            Ok(module)
        })();
        std::future::ready(outcome)
    }

    fn init_import_meta(
        self: Rc<Self>,
        import_meta: &JsObject,
        module: &Module,
        context: &mut Context,
    ) {
        let url_s = module
            .path()
            .and_then(Path::to_str)
            .map(str::to_string)
            .unwrap_or_else(|| self.host.borrow().page_url.clone());
        let _ = import_meta.set(
            PropertyKey::from(js_string!("url")),
            JsValue::from(js_string!(url_s)),
            false,
            context,
        );
    }
}
