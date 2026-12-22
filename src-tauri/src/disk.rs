// Drives and on-demand scan (normal parallel walk, without following links). Read-only.
// With the helper service the scan reads the NTFS MFT instead (see mft.rs).
use crate::util::{file_len, unix_secs, ATTR_REPARSE};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Instant, SystemTime},
};
use sysinfo::Disks;

/// Folders smaller than this are grouped into "loose files and small folders"
pub const KEEP_DIR: u64 = 16 * 1024 * 1024;
/// Files larger than this are shown separately
pub const KEEP_FILE: u64 = 256 * 1024 * 1024;
pub const MAX_CHILDREN: usize = 80;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    mount: String,
    label: String,
    fs: String,
    total: u64,
    free: u64,
    removable: bool,
}

pub fn drives() -> Vec<Drive> {
    let disks = Disks::new_with_refreshed_list();
    let mut out: Vec<Drive> = disks
        .list()
        .iter()
        .map(|d| Drive {
            mount: d.mount_point().to_string_lossy().to_string(),
            label: d.name().to_string_lossy().to_string(),
            fs: d.file_system().to_string_lossy().to_string(),
            total: d.total_space(),
            free: d.available_space(),
            removable: d.is_removable(),
        })
        .filter(|d| d.total > 0)
        .collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

pub struct Node {
    pub name: String,
    pub size: u64,
    pub files: u64,
    /// 0 folder, 1 large file, 2 grouped
    pub kind: u8,
    pub denied: bool,
    pub children: Vec<Node>,
}

/// Flattened tree, sent over the service pipe without hitting the JSON depth limit
pub fn to_flat(res: &ScanResult) -> Value {
    fn walk(n: &Node, parent: i64, out: &mut Vec<Value>) {
        let me = out.len() as i64;
        out.push(json!([parent, n.name, n.size, n.files, n.kind, n.denied]));
        for c in &n.children {
            walk(c, me, out);
        }
    }
    let mut nodes = vec![];
    walk(&res.tree, -1, &mut nodes);
    json!({ "root": res.root, "summary": res.summary, "nodes": nodes, "nodeModules": res.node_modules })
}

pub fn from_flat(v: &Value) -> Option<ScanResult> {
    let arr = v["nodes"].as_array()?;
    let mut parents = Vec::with_capacity(arr.len());
    let mut nodes: Vec<Option<Node>> = Vec::with_capacity(arr.len());
    let mut kids: Vec<Vec<usize>> = vec![vec![]; arr.len()];
    for (i, n) in arr.iter().enumerate() {
        let p = n[0].as_i64()?;
        parents.push(p);
        if p >= 0 {
            // A parent must come before its children; anything else is damaged data
            if p as usize >= i {
                return None;
            }
            kids[p as usize].push(i);
        }
        nodes.push(Some(Node {
            name: n[1].as_str()?.to_string(),
            size: n[2].as_u64()?,
            files: n[3].as_u64()?,
            kind: n[4].as_u64()? as u8,
            denied: n[5].as_bool().unwrap_or(false),
            children: vec![],
        }));
    }
    for i in (0..arr.len()).rev() {
        let children: Vec<Node> = kids[i].iter().filter_map(|&k| nodes[k].take()).collect();
        if let Some(n) = nodes[i].as_mut() {
            n.children = children;
        }
    }
    let tree = nodes.get_mut(0)?.take()?;
    Some(ScanResult {
        root: PathBuf::from(v["root"].as_str()?),
        tree,
        summary: serde_json::from_value(v["summary"].clone()).ok()?,
        node_modules: serde_json::from_value(v["nodeModules"].clone()).unwrap_or_default(),
    })
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NmEntry {
    pub path: String,
    pub size: u64,
    pub modified: u64,
}

#[derive(Default)]
pub struct Ctx {
    pub cancel: AtomicBool,
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub dirs: AtomicU64,
    pub denied: AtomicU64,
    nm: Mutex<Vec<NmEntry>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub root: String,
    pub size: u64,
    pub files: u64,
    pub dirs: u64,
    pub denied: u64,
    pub elapsed_ms: u64,
    pub finished_at: u64,
    pub cancelled: bool,
}

pub struct ScanResult {
    pub root: PathBuf,
    pub tree: Node,
    pub summary: Summary,
    pub node_modules: Vec<NmEntry>,
}

#[derive(Default)]
pub struct DiskState {
    pub running: AtomicBool,
    pub ctx: Mutex<Option<Arc<Ctx>>>,
    pub result: Mutex<Option<ScanResult>>,
}

fn scan_dir(path: &Path, name: String, in_nm: bool, ctx: &Ctx) -> Node {
    let empty = |denied| Node { name: name.clone(), size: 0, files: 0, kind: 0, denied, children: vec![] };
    if ctx.cancel.load(Ordering::Relaxed) {
        return empty(false);
    }
    let rd = match std::fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => {
            ctx.denied.fetch_add(1, Ordering::Relaxed);
            return empty(true);
        }
    };
    ctx.dirs.fetch_add(1, Ordering::Relaxed);
    let mut loose = 0u64;
    let mut nfiles = 0u64;
    let mut big = Vec::new();
    let mut subdirs: Vec<(PathBuf, String, u64)> = Vec::new();
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        if md.file_attributes() & ATTR_REPARSE != 0 {
            continue;
        }
        let fname = e.file_name().to_string_lossy().to_string();
        if md.is_dir() {
            let modified = md.modified().map(unix_secs).unwrap_or(0);
            subdirs.push((e.path(), fname, modified));
        } else {
            let sz = file_len(&md);
            nfiles += 1;
            if sz >= KEEP_FILE {
                big.push(Node { name: fname, size: sz, files: 1, kind: 1, denied: false, children: vec![] });
            } else {
                loose += sz;
            }
        }
    }
    let direct: u64 = loose + big.iter().map(|b| b.size).sum::<u64>();
    ctx.files.fetch_add(nfiles, Ordering::Relaxed);
    ctx.bytes.fetch_add(direct, Ordering::Relaxed);

    let kids: Vec<Node> = subdirs
        .into_par_iter()
        .map(|(p, n, modified)| {
            let is_nm = n.eq_ignore_ascii_case("node_modules");
            let child = scan_dir(&p, n, in_nm || is_nm, ctx);
            if is_nm && !in_nm && child.size > 0 {
                ctx.nm.lock().unwrap().push(NmEntry { path: p.to_string_lossy().to_string(), size: child.size, modified });
            }
            child
        })
        .collect();

    let mut size = direct;
    let mut files = nfiles;
    let mut keep: Vec<Node> = Vec::new();
    let mut small = loose;
    let mut small_files = nfiles - big.len() as u64;
    let mut any_denied = false;
    for k in kids {
        size += k.size;
        files += k.files;
        any_denied |= k.denied;
        if k.size >= KEEP_DIR || (k.denied && k.size == 0) {
            keep.push(k);
        } else {
            small += k.size;
            small_files += k.files;
        }
    }
    keep.extend(big);
    keep.sort_by(|a, b| b.size.cmp(&a.size));
    if keep.len() > MAX_CHILDREN {
        for k in keep.drain(MAX_CHILDREN..) {
            small += k.size;
            small_files += k.files;
        }
    }
    // Inaccessible, empty folders add nothing to the map
    keep.retain(|k| k.size > 0 || k.kind != 0 || !k.denied);
    if small > 0 {
        keep.push(Node { name: String::new(), size: small, files: small_files, kind: 2, denied: false, children: vec![] });
    }
    Node { name, size, files, kind: 0, denied: any_denied && size == 0, children: keep }
}

pub fn run_scan(root: PathBuf, ctx: Arc<Ctx>) -> ScanResult {
    let started = Instant::now();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).stack_size(8 << 20).build().expect("pool");
    let name = root.to_string_lossy().to_string();
    let tree = pool.install(|| scan_dir(&root, name.clone(), false, &ctx));
    let mut nm = ctx.nm.lock().unwrap().clone();
    nm.sort_by(|a, b| b.size.cmp(&a.size));
    let summary = Summary {
        root: name,
        size: tree.size,
        files: ctx.files.load(Ordering::Relaxed),
        dirs: ctx.dirs.load(Ordering::Relaxed),
        denied: ctx.denied.load(Ordering::Relaxed),
        elapsed_ms: started.elapsed().as_millis() as u64,
        finished_at: unix_secs(SystemTime::now()),
        cancelled: ctx.cancel.load(Ordering::Relaxed),
    };
    ScanResult { root, tree, summary, node_modules: nm }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChildView {
    index: u32,
    name: String,
    size: u64,
    files: u64,
    kind: u8,
    denied: bool,
    expandable: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeView {
    path: String,
    name: String,
    size: u64,
    files: u64,
    crumbs: Vec<String>,
    children: Vec<ChildView>,
}

pub fn view(res: &ScanResult, idx: &[u32]) -> Option<NodeView> {
    let mut node = &res.tree;
    let mut path = res.root.clone();
    let mut crumbs = vec![res.summary.root.clone()];
    for &i in idx {
        node = node.children.get(i as usize)?;
        if node.kind != 0 {
            return None;
        }
        path.push(&node.name);
        crumbs.push(node.name.clone());
    }
    Some(NodeView {
        path: path.to_string_lossy().to_string(),
        name: node.name.clone(),
        size: node.size,
        files: node.files,
        crumbs,
        children: node
            .children
            .iter()
            .enumerate()
            .map(|(i, c)| ChildView {
                index: i as u32,
                name: c.name.clone(),
                size: c.size,
                files: c.files,
                kind: c.kind,
                denied: c.denied,
                expandable: c.kind == 0 && !c.children.is_empty(),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, size: u64, files: u64, kind: u8, children: Vec<Node>) -> Node {
        Node { name: name.into(), size, files, kind, denied: false, children }
    }

    fn sample() -> ScanResult {
        let tree = node("C:\\", 600, 6, 0, vec![
            node("Games", 400, 3, 0, vec![node("big.vhdx", 300, 1, 1, vec![]), node("small files", 100, 2, 2, vec![])]),
            Node { denied: true, ..node("Locked", 0, 0, 0, vec![]) },
            node("Users", 200, 3, 0, vec![node("bob", 200, 3, 0, vec![])]),
        ]);
        ScanResult {
            root: PathBuf::from("C:\\"),
            tree,
            summary: Summary { root: "C:\\".into(), size: 600, files: 6, dirs: 4, denied: 1, elapsed_ms: 12, finished_at: 1, cancelled: false },
            node_modules: vec![NmEntry { path: "C:\\p\\node_modules".into(), size: 5, modified: 7 }],
        }
    }

    #[test]
    fn a_scan_survives_the_trip_through_the_service_pipe() {
        let flat = to_flat(&sample());
        let back = from_flat(&flat).expect("valid");
        assert_eq!(to_flat(&back), flat);
        assert_eq!(back.tree.children.len(), 3);
        assert_eq!(back.tree.children[0].children[0].name, "big.vhdx");
        assert!(back.tree.children[1].denied);
        assert_eq!(back.node_modules.len(), 1);
    }

    #[test]
    fn damaged_flat_data_is_refused_instead_of_panicking() {
        use serde_json::json;
        assert!(from_flat(&json!({})).is_none());
        assert!(from_flat(&json!({ "nodes": [], "root": "C:\\" })).is_none());
        assert!(from_flat(&json!({ "nodes": [[-1, "a", "not a number", 0, 0, false]], "root": "C:\\" })).is_none());
        // a parent index that points outside the list
        let bad = json!({ "nodes": [[-1, "a", 1, 1, 0, false], [99, "b", 1, 1, 0, false]], "root": "C:\\" });
        assert!(from_flat(&bad).is_none());
    }
}
