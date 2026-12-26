//! The System Namespace
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use spin::LazyLock;

use crate::cpu::scheduler::sync::rwlock::RwLock;
use crate::memory::IdTable;

pub static NS_NODE_TABLE: LazyLock<RwLock<IdTable<Box<dyn NsNode>>>> =
    LazyLock::new(|| RwLock::new(IdTable::new()));

static SYSTEM_NAMESPACE: Namespace = Namespace {
    subnamespaces: RwLock::new(BTreeMap::new()),
};
pub enum NsError {
    PathUnavailable,
    InvalidNode,
}

pub fn submit_node(node: Box<dyn NsNode>) -> NsNodeId {
    let mut table = NS_NODE_TABLE.write();
    table.insert(node)
}

pub fn create_sns(name: &str) -> Result<Path, NsError> {
    let mut subnamespaces = SYSTEM_NAMESPACE.subnamespaces.write();
    if subnamespaces.contains_key(name) {
        return Err(NsError::PathUnavailable);
    }
    let top_dir = Directory {
        entries: RwLock::new(BTreeMap::new()),
    };
    let subnamespace = Subnamespace {
        top_dir,
    };
    subnamespaces.insert(name.to_string(), subnamespace);
    Ok(Path {
        segments: Vec::from([name.to_string()]),
    })
}

pub type NsNodeId = usize;
pub type NsHandle = u64;
pub struct Path {
    segments: Vec<String>,
}
pub struct Namespace {
    subnamespaces: RwLock<BTreeMap<String, Subnamespace>>,
}

pub struct Subnamespace {
    top_dir: Directory,
}

pub enum NodeType {
    File,
    Directory,
    Interface,
}

pub trait NsNode: Send + Sync {
    fn node_type(&self) -> NodeType;
    fn try_get_handle(&self) -> Option<NsHandle>;
    fn get_handle(&self) -> NsHandle;
    fn get_ref_count(&self) -> usize;
    fn inc_ref_count(&self) -> usize;
    fn dec_ref_count(&self) -> usize;
}

pub struct Directory {
    entries: RwLock<BTreeMap<String, Link>>,
}

pub struct Link {
    target: NsNodeId,
}

impl Drop for Link {
    fn drop(&mut self) {
        let mut drop_node = false;
        if let Ok(node) = NS_NODE_TABLE.read().get(self.target) {
            drop_node = node.dec_ref_count() == 0;
        }
        if drop_node {
            let _ = NS_NODE_TABLE.write().remove(self.target);
        }
    }
}
