use super::types::{
    AidokuChapter, AidokuFilterValue, AidokuManga, AidokuMangaPageResult, AidokuPage,
    AidokuPageContent,
};
use anyhow::{anyhow, Context, Result};
use chrono::{NaiveDate, NaiveDateTime, Utc};
use reqwest::blocking::Client as BlockingClient;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::Method;
use scraper::{Html, Node, Selector};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use wasmi::{Caller, Engine, Extern, Linker, Module, Store};

type Rid = i32;

const DEFAULT_UA: &str =
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Mobile Safari/537.36";

struct HttpRequestState {
    method: Method,
    url: String,
    headers: HashMap<String, String>,
    body: Option<Vec<u8>>,
    timeout_secs: f64,
    resp_status: Option<u16>,
    resp_url: Option<String>,
    resp_headers: HeaderMap,
    resp_body: Option<Vec<u8>>,
}

#[derive(Clone)]
enum HtmlHandle {
    Document {
        doc: Arc<Html>,
        base_uri: String,
    },
    Node {
        doc: Arc<Html>,
        base_uri: String,
        node_id: ego_tree::NodeId,
    },
    ElementList {
        doc: Arc<Html>,
        base_uri: String,
        nodes: Vec<ego_tree::NodeId>,
    },
}

enum Descriptor {
    Buffer(Vec<u8>),
    Request(HttpRequestState),
    Html(HtmlHandle),
}

struct HostState {
    http: BlockingClient,
    next_rid: Rid,
    descriptors: HashMap<Rid, Descriptor>,
    defaults: HashMap<String, Vec<u8>>,
    aborted: bool,
    last_log: Vec<String>,
}

impl HostState {
    fn new(http: BlockingClient) -> Self {
        Self {
            http,
            next_rid: 1,
            descriptors: HashMap::new(),
            defaults: HashMap::new(),
            aborted: false,
            last_log: Vec::new(),
        }
    }

    fn alloc(&mut self, desc: Descriptor) -> Rid {
        let rid = self.next_rid;
        self.next_rid += 1;
        self.descriptors.insert(rid, desc);
        rid
    }

    fn alloc_bytes(&mut self, bytes: Vec<u8>) -> Rid {
        self.alloc(Descriptor::Buffer(bytes))
    }

    fn send_request(&mut self, rid: Rid) -> i32 {
        let Some(Descriptor::Request(req_state)) = self.descriptors.get(&rid) else {
            return -1;
        };
        if req_state.url.trim().is_empty() {
            return -9;
        }
        let Ok(parsed_url) = reqwest::Url::parse(&req_state.url) else {
            return -4;
        };

        let mut builder = self
            .http
            .request(req_state.method.clone(), parsed_url)
            .timeout(Duration::from_secs_f64(req_state.timeout_secs.clamp(5.0, 60.0)));

        let mut has_ua = false;
        for (k, v) in &req_state.headers {
            if k.eq_ignore_ascii_case("user-agent") {
                has_ua = true;
            }
            if let (Ok(name), Ok(val)) = (HeaderName::from_bytes(k.as_bytes()), HeaderValue::from_str(v)) {
                builder = builder.header(name, val);
            }
        }
        if !has_ua {
            builder = builder.header("User-Agent", DEFAULT_UA);
        }
        if let Some(body) = &req_state.body {
            builder = builder.body(body.clone());
        }

        match builder.send() {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let final_url = resp.url().to_string();
                let headers = resp.headers().clone();
                let body = resp.bytes().map(|b| b.to_vec()).unwrap_or_default();
                if let Some(Descriptor::Request(state)) = self.descriptors.get_mut(&rid) {
                    state.resp_status = Some(status);
                    state.resp_url = Some(final_url);
                    state.resp_headers = headers;
                    state.resp_body = Some(body);
                }
                0
            }
            Err(err) => {
                log::warn!("Aidoku net::send failed: {err}");
                -10
            }
        }
    }
}

fn read_wasm_bytes(caller: &mut Caller<'_, HostState>, ptr: i32, len: i32) -> Option<Vec<u8>> {
    if ptr < 0 || len < 0 {
        return None;
    }
    let mem = caller.get_export("memory").and_then(Extern::into_memory)?;
    let mut buf = vec![0u8; len as usize];
    mem.read(caller, ptr as usize, &mut buf).ok()?;
    Some(buf)
}

fn read_wasm_str(caller: &mut Caller<'_, HostState>, ptr: i32, len: i32) -> Option<String> {
    let bytes = read_wasm_bytes(caller, ptr, len)?;
    String::from_utf8(bytes).ok()
}

fn write_wasm_bytes(caller: &mut Caller<'_, HostState>, ptr: i32, bytes: &[u8]) -> bool {
    if ptr < 0 {
        return false;
    }
    let Some(mem) = caller.get_export("memory").and_then(Extern::into_memory) else {
        return false;
    };
    mem.write(caller, ptr as usize, bytes).is_ok()
}

fn element_kind(handle: &HtmlHandle) -> i32 {
    match handle {
        HtmlHandle::Document { .. } => 7,
        HtmlHandle::ElementList { .. } => 6,
        HtmlHandle::Node { doc, node_id, .. } => match doc.tree.get(*node_id).map(|n| n.value()) {
            Some(Node::Document) => 7,
            Some(Node::Element(_)) => 5,
            Some(Node::Text(_)) => 2,
            Some(Node::Comment(_)) => 4,
            Some(_) => 1,
            None => 0,
        },
    }
}

fn element_text(doc: &Html, node_id: ego_tree::NodeId, trim: bool) -> String {
    let Some(node_ref) = doc.tree.get(node_id) else {
        return String::new();
    };
    let mut out = String::new();
    for desc in node_ref.descendants() {
        if let Node::Text(t) = desc.value() {
            out.push_str(t.text.as_ref());
        }
    }
    if trim {
        normalize_ws(&out)
    } else {
        out
    }
}

fn element_own_text(doc: &Html, node_id: ego_tree::NodeId) -> String {
    let Some(node_ref) = doc.tree.get(node_id) else {
        return String::new();
    };
    let mut out = String::new();
    for child in node_ref.children() {
        if let Node::Text(t) = child.value() {
            out.push_str(t.text.as_ref());
        }
    }
    normalize_ws(&out)
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn first_node_of(handle: &HtmlHandle) -> Option<(Arc<Html>, String, ego_tree::NodeId)> {
    match handle {
        HtmlHandle::Document { doc, base_uri } => Some((doc.clone(), base_uri.clone(), doc.root_element().id())),
        HtmlHandle::Node { doc, base_uri, node_id } => Some((doc.clone(), base_uri.clone(), *node_id)),
        HtmlHandle::ElementList { doc, base_uri, nodes } => {
            nodes.first().map(|id| (doc.clone(), base_uri.clone(), *id))
        }
    }
}

fn select_nodes(handle: &HtmlHandle, selector_str: &str) -> Result<(Arc<Html>, String, Vec<ego_tree::NodeId>)> {
    let selector = Selector::parse(selector_str).map_err(|_| anyhow!("invalid css selector"))?;
    match handle {
        HtmlHandle::Document { doc, base_uri } => {
            let nodes = doc.select(&selector).map(|el| el.id()).collect();
            Ok((doc.clone(), base_uri.clone(), nodes))
        }
        HtmlHandle::Node { doc, base_uri, node_id } => {
            let mut nodes = Vec::new();
            if let Some(el) = doc.tree.get(*node_id).and_then(scraper::ElementRef::wrap) {
                for m in el.select(&selector) {
                    nodes.push(m.id());
                }
            }
            Ok((doc.clone(), base_uri.clone(), nodes))
        }
        HtmlHandle::ElementList { doc, base_uri, nodes: list } => {
            let mut out = Vec::new();
            for nid in list {
                if let Some(el) = doc.tree.get(*nid).and_then(scraper::ElementRef::wrap) {
                    for m in el.select(&selector) {
                        out.push(m.id());
                    }
                }
            }
            Ok((doc.clone(), base_uri.clone(), out))
        }
    }
}

fn resolve_attr_url(base_uri: &str, key: &str, val: String) -> String {
    if !matches!(key, "abs:href" | "abs:src" | "abs:data-src" | "abs:data-lazy-src") {
        return val;
    }
    if val.is_empty() || base_uri.is_empty() {
        return val;
    }
    url::Url::parse(base_uri)
        .and_then(|base| base.join(&val))
        .map(|u| u.to_string())
        .unwrap_or(val)
}

fn build_linker(engine: &Engine) -> Result<Linker<HostState>> {
    let mut linker = Linker::new(engine);

    // --- env ---
    linker.func_wrap("env", "abort", |mut caller: Caller<'_, HostState>| {
        caller.data_mut().aborted = true;
    })?;
    linker.func_wrap("env", "print", |mut caller: Caller<'_, HostState>, ptr: i32, len: i32| {
        if let Some(msg) = read_wasm_str(&mut caller, ptr, len) {
            log::debug!("[aidoku-wasm] {msg}");
            let logs = &mut caller.data_mut().last_log;
            if logs.len() < 16 {
                logs.push(msg);
            }
        }
    })?;
    linker.func_wrap("env", "sleep", |_caller: Caller<'_, HostState>, secs: i32| {
        if secs > 0 {
            std::thread::sleep(Duration::from_secs(secs.min(5) as u64));
        }
    })?;
    linker.func_wrap("env", "send_partial_result", |_caller: Caller<'_, HostState>, _ptr: i32| {})?;

    // --- std ---
    linker.func_wrap("std", "destroy", |mut caller: Caller<'_, HostState>, rid: i32| {
        caller.data_mut().descriptors.remove(&rid);
    })?;
    linker.func_wrap("std", "buffer_len", |caller: Caller<'_, HostState>, rid: i32| -> i32 {
        match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Buffer(b)) => b.len() as i32,
            _ => -1,
        }
    })?;
    linker.func_wrap(
        "std",
        "read_buffer",
        |mut caller: Caller<'_, HostState>, rid: i32, buf_ptr: i32, buf_len: i32| -> i32 {
            let Some(Descriptor::Buffer(data)) = caller.data().descriptors.get(&rid) else {
                return -1;
            };
            if buf_len < 0 || data.len() > buf_len as usize {
                return -2;
            }
            let copy = data.clone();
            if write_wasm_bytes(&mut caller, buf_ptr, &copy) {
                0
            } else {
                -3
            }
        },
    )?;
    linker.func_wrap("std", "current_date", |_caller: Caller<'_, HostState>| -> f64 {
        Utc::now().timestamp() as f64
    })?;
    linker.func_wrap("std", "utc_offset", |_caller: Caller<'_, HostState>| -> i64 { 0 })?;
    linker.func_wrap(
        "std",
        "parse_date",
        |mut caller: Caller<'_, HostState>,
         s_ptr: i32,
         s_len: i32,
         f_ptr: i32,
         f_len: i32,
         _loc_ptr: i32,
         _loc_len: i32,
         _tz_ptr: i32,
         _tz_len: i32|
         -> f64 {
            let Some(date_str) = read_wasm_str(&mut caller, s_ptr, s_len) else {
                return -4.0;
            };
            let format = read_wasm_str(&mut caller, f_ptr, f_len).unwrap_or_default();
            parse_swift_date(&date_str, &format)
                .map(|ts| ts as f64)
                .unwrap_or(-5.0)
        },
    )?;

    // --- defaults ---
    linker.func_wrap(
        "defaults",
        "get",
        |mut caller: Caller<'_, HostState>, k_ptr: i32, k_len: i32| -> i32 {
            let Some(key) = read_wasm_str(&mut caller, k_ptr, k_len) else {
                return -1;
            };
            if let Some(val) = caller.data().defaults.get(&key).cloned() {
                caller.data_mut().alloc_bytes(val)
            } else {
                -1
            }
        },
    )?;
    linker.func_wrap(
        "defaults",
        "set",
        |_caller: Caller<'_, HostState>, _k_ptr: i32, _k_len: i32, _kind: i32, _val_ptr: i32| -> i32 {
            0
        },
    )?;

    // --- net ---
    linker.func_wrap("net", "init", |mut caller: Caller<'_, HostState>, method_id: i32| -> i32 {
        let method = match method_id {
            0 => Method::GET,
            1 => Method::POST,
            2 => Method::PUT,
            3 => Method::HEAD,
            4 => Method::DELETE,
            5 => Method::PATCH,
            6 => Method::OPTIONS,
            7 => Method::CONNECT,
            8 => Method::TRACE,
            _ => return -3,
        };
        caller.data_mut().alloc(Descriptor::Request(HttpRequestState {
            method,
            url: String::new(),
            headers: HashMap::new(),
            body: None,
            timeout_secs: 25.0,
            resp_status: None,
            resp_url: None,
            resp_headers: HeaderMap::new(),
            resp_body: None,
        }))
    })?;
    linker.func_wrap(
        "net",
        "set_url",
        |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, len: i32| -> i32 {
            let Some(url) = read_wasm_str(&mut caller, ptr, len) else {
                return -2;
            };
            match caller.data_mut().descriptors.get_mut(&rid) {
                Some(Descriptor::Request(r)) => {
                    r.url = url;
                    0
                }
                _ => -1,
            }
        },
    )?;
    linker.func_wrap(
        "net",
        "set_header",
        |mut caller: Caller<'_, HostState>,
         rid: i32,
         k_ptr: i32,
         k_len: i32,
         v_ptr: i32,
         v_len: i32|
         -> i32 {
            let (Some(k), Some(v)) = (
                read_wasm_str(&mut caller, k_ptr, k_len),
                read_wasm_str(&mut caller, v_ptr, v_len),
            ) else {
                return -2;
            };
            match caller.data_mut().descriptors.get_mut(&rid) {
                Some(Descriptor::Request(r)) => {
                    r.headers.insert(k, v);
                    0
                }
                _ => -1,
            }
        },
    )?;
    linker.func_wrap(
        "net",
        "set_body",
        |mut caller: Caller<'_, HostState>, rid: i32, ptr: i32, len: i32| -> i32 {
            let Some(body) = read_wasm_bytes(&mut caller, ptr, len) else {
                return -2;
            };
            match caller.data_mut().descriptors.get_mut(&rid) {
                Some(Descriptor::Request(r)) => {
                    r.body = Some(body);
                    0
                }
                _ => -1,
            }
        },
    )?;
    linker.func_wrap(
        "net",
        "set_timeout",
        |mut caller: Caller<'_, HostState>, rid: i32, secs: f64| -> i32 {
            match caller.data_mut().descriptors.get_mut(&rid) {
                Some(Descriptor::Request(r)) => {
                    r.timeout_secs = secs;
                    0
                }
                _ => -1,
            }
        },
    )?;
    linker.func_wrap("net", "send", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        caller.data_mut().send_request(rid)
    })?;
    linker.func_wrap(
        "net",
        "send_all",
        |mut caller: Caller<'_, HostState>, ptr: i32, count: i32| -> i32 {
            if count <= 0 {
                return 0;
            }
            let Some(raw) = read_wasm_bytes(&mut caller, ptr, count * 4) else {
                return -1;
            };
            let rids: Vec<i32> = raw
                .chunks_exact(4)
                .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            let mut results = Vec::with_capacity(rids.len() * 4);
            for rid in rids {
                let code = caller.data_mut().send_request(rid);
                let out_val = if code == 0 { rid } else { code };
                results.extend_from_slice(&out_val.to_le_bytes());
            }
            let _ = write_wasm_bytes(&mut caller, ptr, &results);
            0
        },
    )?;
    linker.func_wrap("net", "data_len", |caller: Caller<'_, HostState>, rid: i32| -> i32 {
        match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Request(r)) => r
                .resp_body
                .as_ref()
                .map(|b| b.len() as i32)
                .unwrap_or(-7),
            _ => -1,
        }
    })?;
    linker.func_wrap(
        "net",
        "read_data",
        |mut caller: Caller<'_, HostState>, rid: i32, buf_ptr: i32, buf_len: i32| -> i32 {
            let body = match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Request(r)) => r.resp_body.clone(),
                _ => return -1,
            };
            let Some(bytes) = body else {
                return -7;
            };
            if buf_len < 0 || bytes.len() > buf_len as usize {
                return -6;
            }
            if write_wasm_bytes(&mut caller, buf_ptr, &bytes) {
                0
            } else {
                -11
            }
        },
    )?;
    linker.func_wrap("net", "get_status_code", |caller: Caller<'_, HostState>, rid: i32| -> i32 {
        match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Request(r)) => r.resp_status.map(|s| s as i32).unwrap_or(-8),
            _ => -1,
        }
    })?;
    linker.func_wrap("net", "get_url", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let url = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Request(r)) => r.resp_url.clone().or_else(|| Some(r.url.clone())),
            _ => return -1,
        };
        match url {
            Some(u) => caller.data_mut().alloc_bytes(u.into_bytes()),
            None => -9,
        }
    })?;
    linker.func_wrap(
        "net",
        "get_header",
        |mut caller: Caller<'_, HostState>, rid: i32, k_ptr: i32, k_len: i32| -> i32 {
            let Some(key) = read_wasm_str(&mut caller, k_ptr, k_len) else {
                return -2;
            };
            let val = match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Request(r)) => r
                    .resp_headers
                    .get(key.as_str())
                    .and_then(|v| v.to_str().ok())
                    .map(ToString::to_string),
                _ => return -1,
            };
            match val {
                Some(v) => caller.data_mut().alloc_bytes(v.into_bytes()),
                None => -8,
            }
        },
    )?;
    linker.func_wrap("net", "html", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let (body, base_uri) = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Request(r)) => (
                r.resp_body.clone(),
                r.resp_url.clone().unwrap_or_else(|| r.url.clone()),
            ),
            _ => return -1,
        };
        let Some(bytes) = body else {
            return -7;
        };
        let html_str = String::from_utf8_lossy(&bytes).to_string();
        let doc = Arc::new(Html::parse_document(&html_str));
        caller.data_mut().alloc(Descriptor::Html(HtmlHandle::Document { doc, base_uri }))
    })?;
    linker.func_wrap("net", "get_image", |_caller: Caller<'_, HostState>, _rid: i32| -> i32 { -12 })?;
    linker.func_wrap(
        "net",
        "set_rate_limit",
        |_caller: Caller<'_, HostState>, _permits: i32, _period: i32, _unit: i32| {},
    )?;

    // --- html ---
    linker.func_wrap(
        "html",
        "parse",
        |mut caller: Caller<'_, HostState>,
         h_ptr: i32,
         h_len: i32,
         b_ptr: i32,
         b_len: i32|
         -> i32 {
            let Some(raw) = read_wasm_str(&mut caller, h_ptr, h_len) else {
                return -2;
            };
            let base_uri = if b_len > 0 {
                read_wasm_str(&mut caller, b_ptr, b_len).unwrap_or_default()
            } else {
                String::new()
            };
            let doc = Arc::new(Html::parse_document(&raw));
            caller.data_mut().alloc(Descriptor::Html(HtmlHandle::Document { doc, base_uri }))
        },
    )?;
    linker.func_wrap(
        "html",
        "parse_fragment",
        |mut caller: Caller<'_, HostState>,
         h_ptr: i32,
         h_len: i32,
         b_ptr: i32,
         b_len: i32|
         -> i32 {
            let Some(raw) = read_wasm_str(&mut caller, h_ptr, h_len) else {
                return -2;
            };
            let base_uri = if b_len > 0 {
                read_wasm_str(&mut caller, b_ptr, b_len).unwrap_or_default()
            } else {
                String::new()
            };
            let doc = Arc::new(Html::parse_fragment(&raw));
            caller.data_mut().alloc(Descriptor::Html(HtmlHandle::Document { doc, base_uri }))
        },
    )?;
    linker.func_wrap(
        "html",
        "kind",
        |caller: Caller<'_, HostState>, rid: i32| -> i32 {
            match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Html(h)) => element_kind(h),
                _ => -1,
            }
        },
    )?;
    linker.func_wrap(
        "html",
        "select",
        |mut caller: Caller<'_, HostState>, rid: i32, q_ptr: i32, q_len: i32| -> i32 {
            let Some(query) = read_wasm_str(&mut caller, q_ptr, q_len) else {
                return -2;
            };
            let handle = match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Html(h)) => h.clone(),
                _ => return -1,
            };
            match select_nodes(&handle, &query) {
                Ok((doc, base_uri, nodes)) => caller
                    .data_mut()
                    .alloc(Descriptor::Html(HtmlHandle::ElementList { doc, base_uri, nodes })),
                Err(_) => -4,
            }
        },
    )?;
    linker.func_wrap(
        "html",
        "select_first",
        |mut caller: Caller<'_, HostState>, rid: i32, q_ptr: i32, q_len: i32| -> i32 {
            let Some(query) = read_wasm_str(&mut caller, q_ptr, q_len) else {
                return -2;
            };
            let handle = match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Html(h)) => h.clone(),
                _ => return -1,
            };
            match select_nodes(&handle, &query) {
                Ok((doc, base_uri, nodes)) => match nodes.first() {
                    Some(nid) => caller
                        .data_mut()
                        .alloc(Descriptor::Html(HtmlHandle::Node { doc, base_uri, node_id: *nid })),
                    None => -5,
                },
                Err(_) => -4,
            }
        },
    )?;
    linker.func_wrap("html", "size", |caller: Caller<'_, HostState>, rid: i32| -> i32 {
        match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(HtmlHandle::ElementList { nodes, .. })) => nodes.len() as i32,
            Some(Descriptor::Html(_)) => 1,
            _ => -1,
        }
    })?;
    linker.func_wrap(
        "html",
        "get",
        |mut caller: Caller<'_, HostState>, rid: i32, index: i32| -> i32 {
            let item = match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Html(HtmlHandle::ElementList { doc, base_uri, nodes })) => {
                    if index < 0 {
                        None
                    } else {
                        nodes
                            .get(index as usize)
                            .map(|nid| (doc.clone(), base_uri.clone(), *nid))
                    }
                }
                _ => return -1,
            };
            match item {
                Some((doc, base_uri, node_id)) => caller
                    .data_mut()
                    .alloc(Descriptor::Html(HtmlHandle::Node { doc, base_uri, node_id })),
                None => -5,
            }
        },
    )?;
    linker.func_wrap("html", "first", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        match first_node_of(&handle) {
            Some((doc, base_uri, node_id)) => caller
                .data_mut()
                .alloc(Descriptor::Html(HtmlHandle::Node { doc, base_uri, node_id })),
            None => -5,
        }
    })?;
    linker.func_wrap("html", "last", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let item = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(HtmlHandle::ElementList { doc, base_uri, nodes })) => {
                nodes.last().map(|nid| (doc.clone(), base_uri.clone(), *nid))
            }
            Some(Descriptor::Html(h)) => first_node_of(h),
            _ => return -1,
        };
        match item {
            Some((doc, base_uri, node_id)) => caller
                .data_mut()
                .alloc(Descriptor::Html(HtmlHandle::Node { doc, base_uri, node_id })),
            None => -5,
        }
    })?;
    linker.func_wrap("html", "text", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let text = match &handle {
            HtmlHandle::ElementList { doc, nodes, .. } => nodes
                .iter()
                .map(|nid| element_text(doc, *nid, true))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            _ => first_node_of(&handle)
                .map(|(doc, _, nid)| element_text(&doc, nid, true))
                .unwrap_or_default(),
        };
        caller.data_mut().alloc_bytes(text.into_bytes())
    })?;
    linker.func_wrap(
        "html",
        "untrimmed_text",
        |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
            let handle = match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Html(h)) => h.clone(),
                _ => return -1,
            };
            let text = first_node_of(&handle)
                .map(|(doc, _, nid)| element_text(&doc, nid, false))
                .unwrap_or_default();
            caller.data_mut().alloc_bytes(text.into_bytes())
        },
    )?;
    linker.func_wrap("html", "own_text", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let text = first_node_of(&handle)
            .map(|(doc, _, nid)| element_own_text(&doc, nid))
            .unwrap_or_default();
        caller.data_mut().alloc_bytes(text.into_bytes())
    })?;
    linker.func_wrap("html", "data", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let text = first_node_of(&handle)
            .map(|(doc, _, nid)| element_text(&doc, nid, false))
            .unwrap_or_default();
        caller.data_mut().alloc_bytes(text.into_bytes())
    })?;
    linker.func_wrap("html", "html", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let out = first_node_of(&handle)
            .and_then(|(doc, _, nid)| doc.tree.get(nid).and_then(scraper::ElementRef::wrap).map(|e| e.inner_html()))
            .unwrap_or_default();
        caller.data_mut().alloc_bytes(out.into_bytes())
    })?;
    linker.func_wrap("html", "outer_html", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let out = first_node_of(&handle)
            .and_then(|(doc, _, nid)| doc.tree.get(nid).and_then(scraper::ElementRef::wrap).map(|e| e.html()))
            .unwrap_or_default();
        caller.data_mut().alloc_bytes(out.into_bytes())
    })?;
    linker.func_wrap(
        "html",
        "attr",
        |mut caller: Caller<'_, HostState>, rid: i32, k_ptr: i32, k_len: i32| -> i32 {
            let Some(key) = read_wasm_str(&mut caller, k_ptr, k_len) else {
                return -2;
            };
            let handle = match caller.data().descriptors.get(&rid) {
                Some(Descriptor::Html(h)) => h.clone(),
                _ => return -1,
            };
            let Some((doc, base_uri, nid)) = first_node_of(&handle) else {
                return -5;
            };
            let lookup_key = key.strip_prefix("abs:").unwrap_or(&key);
            let val = doc
                .tree
                .get(nid)
                .and_then(scraper::ElementRef::wrap)
                .and_then(|el| el.value().attr(lookup_key))
                .map(|v| resolve_attr_url(&base_uri, &key, v.to_string()));
            match val {
                Some(v) => caller.data_mut().alloc_bytes(v.into_bytes()),
                None => caller.data_mut().alloc_bytes(Vec::new()),
            }
        },
    )?;
    linker.func_wrap(
        "html",
        "has_attr",
        |mut caller: Caller<'_, HostState>, rid: i32, k_ptr: i32, k_len: i32| -> i32 {
            let Some(key) = read_wasm_str(&mut caller, k_ptr, k_len) else {
                return 0;
            };
            let Some(Descriptor::Html(handle)) = caller.data().descriptors.get(&rid) else {
                return 0;
            };
            let has = first_node_of(handle)
                .and_then(|(doc, _, nid)| doc.tree.get(nid).and_then(scraper::ElementRef::wrap).map(|el| el.value().attr(&key).is_some()))
                .unwrap_or(false);
            i32::from(has)
        },
    )?;
    linker.func_wrap("html", "tag_name", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let tag = first_node_of(&handle)
            .and_then(|(doc, _, nid)| doc.tree.get(nid).and_then(scraper::ElementRef::wrap).map(|el| el.value().name().to_string()))
            .unwrap_or_default();
        caller.data_mut().alloc_bytes(tag.into_bytes())
    })?;
    linker.func_wrap("html", "class_name", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let cls = first_node_of(&handle)
            .and_then(|(doc, _, nid)| doc.tree.get(nid).and_then(scraper::ElementRef::wrap).and_then(|el| el.value().attr("class").map(ToString::to_string)))
            .unwrap_or_default();
        caller.data_mut().alloc_bytes(cls.into_bytes())
    })?;
    linker.func_wrap("html", "id", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let id_val = first_node_of(&handle)
            .and_then(|(doc, _, nid)| doc.tree.get(nid).and_then(scraper::ElementRef::wrap).and_then(|el| el.value().id().map(ToString::to_string)))
            .unwrap_or_default();
        caller.data_mut().alloc_bytes(id_val.into_bytes())
    })?;
    linker.func_wrap(
        "html",
        "has_class",
        |mut caller: Caller<'_, HostState>, rid: i32, c_ptr: i32, c_len: i32| -> i32 {
            let Some(cls) = read_wasm_str(&mut caller, c_ptr, c_len) else {
                return 0;
            };
            let Some(Descriptor::Html(handle)) = caller.data().descriptors.get(&rid) else {
                return 0;
            };
            let has = first_node_of(handle)
                .and_then(|(doc, _, nid)| {
                    doc.tree.get(nid).and_then(scraper::ElementRef::wrap).map(|el| {
                        el.value()
                            .classes()
                            .any(|c| c == cls)
                    })
                })
                .unwrap_or(false);
            i32::from(has)
        },
    )?;
    linker.func_wrap("html", "base_uri", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let base = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(HtmlHandle::Document { base_uri, .. })) => base_uri.clone(),
            Some(Descriptor::Html(HtmlHandle::Node { base_uri, .. })) => base_uri.clone(),
            Some(Descriptor::Html(HtmlHandle::ElementList { base_uri, .. })) => base_uri.clone(),
            _ => return -1,
        };
        caller.data_mut().alloc_bytes(base.into_bytes())
    })?;
    linker.func_wrap("html", "children", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let Some((doc, base_uri, nid)) = first_node_of(&handle) else {
            return -5;
        };
        let children: Vec<_> = doc
            .tree
            .get(nid)
            .map(|n| {
                n.children()
                    .filter(|c| matches!(c.value(), Node::Element(_)))
                    .map(|c| c.id())
                    .collect()
            })
            .unwrap_or_default();
        caller
            .data_mut()
            .alloc(Descriptor::Html(HtmlHandle::ElementList { doc, base_uri, nodes: children }))
    })?;
    linker.func_wrap("html", "child_nodes", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let Some((doc, base_uri, nid)) = first_node_of(&handle) else {
            return -5;
        };
        let children: Vec<_> = doc
            .tree
            .get(nid)
            .map(|n| n.children().map(|c| c.id()).collect())
            .unwrap_or_default();
        caller
            .data_mut()
            .alloc(Descriptor::Html(HtmlHandle::ElementList { doc, base_uri, nodes: children }))
    })?;
    linker.func_wrap("html", "parent", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let Some((doc, base_uri, nid)) = first_node_of(&handle) else {
            return -5;
        };
        let parent = doc.tree.get(nid).and_then(|n| n.parent()).map(|p| p.id());
        match parent {
            Some(pid) => caller
                .data_mut()
                .alloc(Descriptor::Html(HtmlHandle::Node { doc, base_uri, node_id: pid })),
            None => -5,
        }
    })?;
    linker.func_wrap("html", "siblings", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let Some((doc, base_uri, nid)) = first_node_of(&handle) else {
            return -5;
        };
        let sibs: Vec<_> = doc
            .tree
            .get(nid)
            .and_then(|n| n.parent())
            .map(|p| p.children().filter(|c| c.id() != nid && matches!(c.value(), Node::Element(_))).map(|c| c.id()).collect())
            .unwrap_or_default();
        caller
            .data_mut()
            .alloc(Descriptor::Html(HtmlHandle::ElementList { doc, base_uri, nodes: sibs }))
    })?;
    linker.func_wrap("html", "next", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let Some((doc, base_uri, nid)) = first_node_of(&handle) else {
            return -5;
        };
        let next_id = doc
            .tree
            .get(nid)
            .and_then(|n| n.next_siblings().find(|s| matches!(s.value(), Node::Element(_))))
            .map(|s| s.id());
        match next_id {
            Some(id) => caller
                .data_mut()
                .alloc(Descriptor::Html(HtmlHandle::Node { doc, base_uri, node_id: id })),
            None => -5,
        }
    })?;
    linker.func_wrap("html", "previous", |mut caller: Caller<'_, HostState>, rid: i32| -> i32 {
        let handle = match caller.data().descriptors.get(&rid) {
            Some(Descriptor::Html(h)) => h.clone(),
            _ => return -1,
        };
        let Some((doc, base_uri, nid)) = first_node_of(&handle) else {
            return -5;
        };
        let prev_id = doc
            .tree
            .get(nid)
            .and_then(|n| n.prev_siblings().find(|s| matches!(s.value(), Node::Element(_))))
            .map(|s| s.id());
        match prev_id {
            Some(id) => caller
                .data_mut()
                .alloc(Descriptor::Html(HtmlHandle::Node { doc, base_uri, node_id: id })),
            None => -5,
        }
    })?;

    Ok(linker)
}

fn parse_swift_date(date_str: &str, swift_format: &str) -> Option<i64> {
    let trimmed = date_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp());
    }
    let fmt = swift_format
        .replace("yyyy", "%Y")
        .replace("MMMM", "%B")
        .replace("MMM", "%b")
        .replace("MM", "%m")
        .replace("dd", "%d")
        .replace("HH", "%H")
        .replace("mm", "%M")
        .replace("ss", "%S");
    if !fmt.is_empty() {
        if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, &fmt) {
            return Some(dt.and_utc().timestamp());
        }
        if let Ok(d) = NaiveDate::parse_from_str(trimmed, &fmt) {
            return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
        }
    }
    for fallback in ["%Y-%m-%d", "%B %d, %Y", "%b %d, %Y", "%d %B %Y", "%d %b %Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(trimmed, fallback) {
            return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
        }
    }
    None
}

pub struct AidokuInstance {
    store: Store<HostState>,
    instance: wasmi::Instance,
}

impl AidokuInstance {
    pub fn load(wasm_bytes: &[u8]) -> Result<Self> {
        let http = BlockingClient::builder()
            .user_agent(DEFAULT_UA)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()?;

        let engine = Engine::default();
        let module = Module::new(&engine, wasm_bytes)
            .context("failed to compile Aidoku WASM module")?;
        let linker = build_linker(&engine)?;
        let mut store = Store::new(&engine, HostState::new(http));
        let instance = linker
            .instantiate(&mut store, &module)
            .context("failed to instantiate Aidoku WASM module (source may require unsupported host import)")?
            .start(&mut store)
            .context("failed to run WASM start section")?;

        if let Ok(start_fn) = instance.get_typed_func::<(), ()>(&store, "start") {
            let _ = start_fn.call(&mut store, ());
        }

        Ok(Self { store, instance })
    }

    fn alloc_postcard<T: Serialize>(&mut self, val: &T) -> Result<Rid> {
        let bytes = postcard::to_allocvec(val)?;
        Ok(self.store.data_mut().alloc_bytes(bytes))
    }

    fn read_result<T: DeserializeOwned>(&mut self, ptr: i32) -> Result<T> {
        if ptr < 0 {
            let logs = self.store.data().last_log.join(" | ");
            return Err(anyhow!(
                "Aidoku source error code {ptr}{}",
                if logs.is_empty() {
                    String::new()
                } else {
                    format!(": {logs}")
                }
            ));
        }
        let memory = self
            .instance
            .get_memory(&self.store, "memory")
            .ok_or_else(|| anyhow!("WASM module missing memory export"))?;

        let mut hdr = [0u8; 8];
        memory
            .read(&self.store, ptr as usize, &mut hdr)
            .context("failed to read Aidoku result header")?;
        let len = i32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);

        let parsed: Result<T> = if len == -1 {
            let mut real_len_bytes = [0u8; 4];
            memory
                .read(&self.store, (ptr + 8) as usize, &mut real_len_bytes)
                .context("failed to read Aidoku error length")?;
            let real_len = i32::from_le_bytes(real_len_bytes);
            if real_len > 12 {
                let mut msg_bytes = vec![0u8; (real_len - 12) as usize];
                let _ = memory.read(&self.store, (ptr + 12) as usize, &mut msg_bytes);
                let msg = String::from_utf8_lossy(&msg_bytes).to_string();
                Err(anyhow!("Aidoku source error: {msg}"))
            } else {
                Err(anyhow!("Aidoku source returned an error"))
            }
        } else if len >= 8 {
            let payload_len = (len - 8) as usize;
            let mut payload = vec![0u8; payload_len];
            memory
                .read(&self.store, (ptr + 8) as usize, &mut payload)
                .context("failed to read Aidoku result payload")?;
            postcard::from_bytes(&payload).context("failed to deserialize Aidoku postcard payload")
        } else {
            Err(anyhow!("Invalid Aidoku result header length: {len}"))
        };

        if let Ok(free_fn) = self.instance.get_typed_func::<i32, ()>(&self.store, "free_result") {
            let _ = free_fn.call(&mut self.store, ptr);
        }

        parsed
    }

    pub fn search(&mut self, query: &str, page: i32) -> Result<AidokuMangaPageResult> {
        let query_rid = self.store.data_mut().alloc_bytes(query.trim().as_bytes().to_vec());
        let filters: Vec<AidokuFilterValue> = Vec::new();
        let filters_rid = self.alloc_postcard(&filters)?;

        let func = self
            .instance
            .get_typed_func::<(i32, i32, i32), i32>(&self.store, "get_search_manga_list")
            .context("source missing get_search_manga_list export")?;
        let res_ptr = func.call(&mut self.store, (query_rid, page.max(1), filters_rid))?;
        self.store.data_mut().descriptors.remove(&query_rid);
        self.store.data_mut().descriptors.remove(&filters_rid);
        self.read_result(res_ptr)
    }

    pub fn manga_update(
        &mut self,
        manga: &AidokuManga,
        needs_details: bool,
        needs_chapters: bool,
    ) -> Result<AidokuManga> {
        let manga_rid = self.alloc_postcard(manga)?;
        let func = self
            .instance
            .get_typed_func::<(i32, i32, i32), i32>(&self.store, "get_manga_update")
            .context("source missing get_manga_update export")?;
        let res_ptr = func.call(
            &mut self.store,
            (manga_rid, i32::from(needs_details), i32::from(needs_chapters)),
        )?;
        self.store.data_mut().descriptors.remove(&manga_rid);
        self.read_result(res_ptr)
    }

    pub fn page_list(
        &mut self,
        manga: &AidokuManga,
        chapter: &AidokuChapter,
    ) -> Result<Vec<AidokuPage>> {
        let manga_rid = self.alloc_postcard(manga)?;
        let chapter_rid = self.alloc_postcard(chapter)?;
        let func = self
            .instance
            .get_typed_func::<(i32, i32), i32>(&self.store, "get_page_list")
            .context("source missing get_page_list export")?;
        let res_ptr = func.call(&mut self.store, (manga_rid, chapter_rid))?;
        self.store.data_mut().descriptors.remove(&manga_rid);
        self.store.data_mut().descriptors.remove(&chapter_rid);
        let pages: Vec<AidokuPage> = self.read_result(res_ptr)?;
        Ok(pages
            .into_iter()
            .filter(|p| matches!(p.content, AidokuPageContent::Url(_, _)))
            .collect())
    }
}
