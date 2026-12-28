//! Bounded, typed, keyed collections for reactive Qorvexa applications.
//!
//! Mutations are applied transactionally: a failed operation leaves the collection,
//! revision and subscribers untouched. Subscribers receive one batch event per
//! committed transaction, allowing UI hosts to synchronize keyed virtual lists.

use std::collections::HashMap;
use std::fmt;
use std::sync::mpsc::{self, Receiver, Sender};

pub const MAX_COLLECTION_ITEMS: usize = 1_000_000;
pub const MAX_COLLECTION_KEY_BYTES: usize = 256;
pub const MAX_COLLECTION_BATCH_OPERATIONS: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxCollectionEntry<T> {
    pub key: String,
    pub value: T,
}

#[derive(Debug, Clone, PartialEq)]
pub enum QxCollectionOperation<T> {
    Insert { index: usize, key: String, value: T },
    Update { key: String, value: T },
    Remove { key: String },
    Move { key: String, to_index: usize },
    Clear,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QxCollectionChange<T> {
    pub revision: u64,
    pub operations: Vec<QxCollectionOperation<T>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxCollectionError(pub String);

impl fmt::Display for QxCollectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for QxCollectionError {}

/// An ordered, typed collection addressed by stable application-defined keys.
///
/// The collection is host-neutral. A host can subscribe to revisioned batches
/// and apply insert/update/remove/move operations to a browser or native list.
pub struct QxCollection<T> {
    entries: Vec<QxCollectionEntry<T>>,
    positions: HashMap<String, usize>,
    revision: u64,
    subscribers: Vec<Sender<QxCollectionChange<T>>>,
}

impl<T> Default for QxCollection<T> {
    fn default() -> Self {
        Self { entries: Vec::new(), positions: HashMap::new(), revision: 0, subscribers: Vec::new() }
    }
}

impl<T: Clone + PartialEq> QxCollection<T> {
    pub fn new() -> Self { Self::default() }

    pub fn len(&self) -> usize { self.entries.len() }

    pub fn is_empty(&self) -> bool { self.entries.is_empty() }

    pub fn revision(&self) -> u64 { self.revision }

    pub fn get(&self, key: &str) -> Option<&T> {
        self.positions.get(key).and_then(|index| self.entries.get(*index)).map(|entry| &entry.value)
    }

    pub fn get_index(&self, index: usize) -> Option<&QxCollectionEntry<T>> {
        self.entries.get(index)
    }

    pub fn index_of(&self, key: &str) -> Option<usize> {
        self.positions.get(key).copied()
    }

    pub fn snapshot(&self) -> Vec<QxCollectionEntry<T>> {
        self.entries.clone()
    }

    /// Copy a validated subrange for a virtual-list window without exposing mutable storage.
    pub fn window(&self, start: usize, end: usize) -> Result<Vec<QxCollectionEntry<T>>, QxCollectionError> {
        if start > end || end > self.entries.len() {
            return Err(QxCollectionError("collection window range is out of bounds".into()));
        }
        Ok(self.entries[start..end].to_vec())
    }

    /// Resolve the current platform-neutral virtual-list window into typed rows.
    pub fn visible_window(
        &self,
        list: &crate::qx_ui::QxVirtualList,
    ) -> Result<Vec<QxCollectionEntry<T>>, QxCollectionError> {
        let window = list.window();
        self.window(window.start, window.end)
    }

    /// Subscribe to committed change batches. Disconnected receivers are pruned
    /// automatically on the next successful mutation.
    pub fn subscribe(&mut self) -> Receiver<QxCollectionChange<T>> {
        let (sender, receiver) = mpsc::channel();
        self.subscribers.push(sender);
        receiver
    }

    fn next_revision(&self) -> Result<u64, QxCollectionError> {
        self.revision.checked_add(1)
            .ok_or_else(|| QxCollectionError("collection revision space exhausted".into()))
    }

    fn commit_change(&mut self, revision: u64, operations: Vec<QxCollectionOperation<T>>) {
        self.revision = revision;
        let change = QxCollectionChange { revision, operations };
        self.subscribers.retain(|subscriber| subscriber.send(change.clone()).is_ok());
    }

    /// Fast path for one mutation: avoids cloning the full collection before commit.
    fn apply_one(&mut self, operation: QxCollectionOperation<T>) -> Result<bool, QxCollectionError> {
        match operation {
            QxCollectionOperation::Insert { index, key, value } => {
                validate_key(&key)?;
                if self.entries.len() >= MAX_COLLECTION_ITEMS {
                    return Err(QxCollectionError("collection exceeds the maximum item count".into()));
                }
                if self.positions.contains_key(&key) {
                    return Err(QxCollectionError(format!("collection key '{key}' already exists")));
                }
                if index > self.entries.len() {
                    return Err(QxCollectionError("collection insertion index is out of range".into()));
                }
                let revision = self.next_revision()?;
                self.entries.insert(index, QxCollectionEntry { key: key.clone(), value: value.clone() });
                for position in self.positions.values_mut() {
                    if *position >= index { *position += 1; }
                }
                self.positions.insert(key.clone(), index);
                self.commit_change(revision, vec![QxCollectionOperation::Insert { index, key, value }]);
                Ok(true)
            }
            QxCollectionOperation::Update { key, value } => {
                validate_key(&key)?;
                let Some(index) = self.positions.get(&key).copied() else {
                    return Err(QxCollectionError(format!("collection key '{key}' does not exist")));
                };
                if self.entries[index].value == value { return Ok(false); }
                let revision = self.next_revision()?;
                self.entries[index].value = value.clone();
                self.commit_change(revision, vec![QxCollectionOperation::Update { key, value }]);
                Ok(true)
            }
            QxCollectionOperation::Remove { key } => {
                validate_key(&key)?;
                let Some(index) = self.positions.get(&key).copied() else {
                    return Err(QxCollectionError(format!("collection key '{key}' does not exist")));
                };
                let revision = self.next_revision()?;
                self.entries.remove(index);
                self.positions.remove(&key);
                for position in self.positions.values_mut() {
                    if *position > index { *position -= 1; }
                }
                self.commit_change(revision, vec![QxCollectionOperation::Remove { key }]);
                Ok(true)
            }
            QxCollectionOperation::Move { key, to_index } => {
                validate_key(&key)?;
                let Some(from_index) = self.positions.get(&key).copied() else {
                    return Err(QxCollectionError(format!("collection key '{key}' does not exist")));
                };
                if to_index >= self.entries.len() {
                    return Err(QxCollectionError("collection move index is out of range".into()));
                }
                if from_index == to_index { return Ok(false); }
                let revision = self.next_revision()?;
                let entry = self.entries.remove(from_index);
                if from_index < to_index {
                    for position in self.positions.values_mut() {
                        if *position > from_index && *position <= to_index { *position -= 1; }
                    }
                } else {
                    for position in self.positions.values_mut() {
                        if *position >= to_index && *position < from_index { *position += 1; }
                    }
                }
                self.entries.insert(to_index, entry);
                self.positions.insert(key.clone(), to_index);
                self.commit_change(revision, vec![QxCollectionOperation::Move { key, to_index }]);
                Ok(true)
            }
            QxCollectionOperation::Clear => {
                if self.entries.is_empty() { return Ok(false); }
                let revision = self.next_revision()?;
                self.entries.clear();
                self.positions.clear();
                self.commit_change(revision, vec![QxCollectionOperation::Clear]);
                Ok(true)
            }
        }
    }

    /// Apply a group of operations atomically and emit one revisioned change.
    /// Returns false when every requested operation is a no-op.
    pub fn apply(&mut self, mut operations: Vec<QxCollectionOperation<T>>) -> Result<bool, QxCollectionError> {
        if operations.is_empty() { return Ok(false); }
        if operations.len() > MAX_COLLECTION_BATCH_OPERATIONS {
            return Err(QxCollectionError("collection batch exceeds the operation limit".into()));
        }
        if operations.len() == 1 {
            return self.apply_one(operations.remove(0));
        }

        let mut staged = self.entries.clone();
        let mut staged_positions = self.positions.clone();
        let mut applied = Vec::with_capacity(operations.len());
        for operation in operations {
            match operation {
                QxCollectionOperation::Insert { index, key, value } => {
                    validate_key(&key)?;
                    if staged.len() >= MAX_COLLECTION_ITEMS {
                        return Err(QxCollectionError("collection exceeds the maximum item count".into()));
                    }
                    if staged_positions.contains_key(&key) {
                        return Err(QxCollectionError(format!("collection key '{key}' already exists")));
                    }
                    if index > staged.len() {
                        return Err(QxCollectionError("collection insertion index is out of range".into()));
                    }
                    staged.insert(index, QxCollectionEntry { key: key.clone(), value: value.clone() });
                    for position in staged_positions.values_mut() {
                        if *position >= index { *position += 1; }
                    }
                    staged_positions.insert(key.clone(), index);
                    applied.push(QxCollectionOperation::Insert { index, key, value });
                }
                QxCollectionOperation::Update { key, value } => {
                    validate_key(&key)?;
                    let Some(index) = staged_positions.get(&key).copied() else {
                        return Err(QxCollectionError(format!("collection key '{key}' does not exist")));
                    };
                    let entry = &mut staged[index];
                    if entry.value != value {
                        entry.value = value.clone();
                        applied.push(QxCollectionOperation::Update { key, value });
                    }
                }
                QxCollectionOperation::Remove { key } => {
                    validate_key(&key)?;
                    let Some(index) = staged_positions.remove(&key) else {
                        return Err(QxCollectionError(format!("collection key '{key}' does not exist")));
                    };
                    staged.remove(index);
                    for position in staged_positions.values_mut() {
                        if *position > index { *position -= 1; }
                    }
                    applied.push(QxCollectionOperation::Remove { key });
                }
                QxCollectionOperation::Move { key, to_index } => {
                    validate_key(&key)?;
                    let Some(from_index) = staged_positions.get(&key).copied() else {
                        return Err(QxCollectionError(format!("collection key '{key}' does not exist")));
                    };
                    if to_index >= staged.len() {
                        return Err(QxCollectionError("collection move index is out of range".into()));
                    }
                    if from_index != to_index {
                        let entry = staged.remove(from_index);
                        if from_index < to_index {
                            for position in staged_positions.values_mut() {
                                if *position > from_index && *position <= to_index { *position -= 1; }
                            }
                        } else {
                            for position in staged_positions.values_mut() {
                                if *position >= to_index && *position < from_index { *position += 1; }
                            }
                        }
                        staged.insert(to_index, entry);
                        staged_positions.insert(key.clone(), to_index);
                        applied.push(QxCollectionOperation::Move { key, to_index });
                    }
                }
                QxCollectionOperation::Clear => {
                    if !staged.is_empty() {
                        staged.clear();
                        staged_positions.clear();
                        applied.push(QxCollectionOperation::Clear);
                    }
                }
            }
        }

        if applied.is_empty() { return Ok(false); }
        let revision = self.next_revision()?;
        self.entries = staged;
        self.positions = staged_positions;
        self.commit_change(revision, applied);
        Ok(true)
    }

    pub fn insert(&mut self, index: usize, key: impl Into<String>, value: T) -> Result<bool, QxCollectionError> {
        self.apply(vec![QxCollectionOperation::Insert { index, key: key.into(), value }])
    }

    pub fn push(&mut self, key: impl Into<String>, value: T) -> Result<bool, QxCollectionError> {
        self.apply(vec![QxCollectionOperation::Insert {
            index: self.entries.len(), key: key.into(), value,
        }])
    }

    pub fn update(&mut self, key: impl Into<String>, value: T) -> Result<bool, QxCollectionError> {
        self.apply(vec![QxCollectionOperation::Update { key: key.into(), value }])
    }

    pub fn remove(&mut self, key: impl Into<String>) -> Result<bool, QxCollectionError> {
        self.apply(vec![QxCollectionOperation::Remove { key: key.into() }])
    }

    pub fn move_to(&mut self, key: impl Into<String>, to_index: usize) -> Result<bool, QxCollectionError> {
        self.apply(vec![QxCollectionOperation::Move { key: key.into(), to_index }])
    }

    pub fn clear(&mut self) -> Result<bool, QxCollectionError> {
        self.apply(vec![QxCollectionOperation::Clear])
    }
}

fn validate_key(key: &str) -> Result<(), QxCollectionError> {
    if key.trim().is_empty() {
        return Err(QxCollectionError("collection keys cannot be empty".into()));
    }
    if key.len() > MAX_COLLECTION_KEY_BYTES {
        return Err(QxCollectionError("collection key exceeds the configured size limit".into()));
    }
    if key.chars().any(char::is_control) {
        return Err(QxCollectionError("collection keys cannot contain control characters".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Post { title: String, likes: u32 }

    fn post(title: &str) -> Post {
        Post { title: title.into(), likes: 0 }
    }

    #[test]
    fn keyed_collection_supports_typed_ordered_crud_and_reordering() {
        let mut collection = QxCollection::new();
        collection.push("a", post("First")).unwrap();
        collection.push("b", post("Second")).unwrap();
        collection.insert(1, "c", post("Middle")).unwrap();
        assert_eq!(collection.len(), 3);
        assert_eq!(collection.index_of("c"), Some(1));
        assert_eq!(collection.get("b").unwrap().title, "Second");

        collection.update("b", Post { title: "Second".into(), likes: 7 }).unwrap();
        assert_eq!(collection.get("b").unwrap().likes, 7);
        collection.move_to("b", 0).unwrap();
        assert_eq!(collection.get_index(0).unwrap().key, "b");
        assert_eq!(collection.index_of("b"), Some(0));
        assert_eq!(collection.index_of("a"), Some(1));
        collection.remove("c").unwrap();
        assert_eq!(collection.index_of("a"), Some(1));
        assert_eq!(collection.len(), 2);
        assert_eq!(collection.revision(), 6);
    }

    #[test]
    fn subscribers_receive_one_revisioned_batch_per_commit() {
        let mut collection = QxCollection::new();
        let receiver = collection.subscribe();
        collection.apply(vec![
            QxCollectionOperation::Insert { index: 0, key: "a".into(), value: post("A") },
            QxCollectionOperation::Insert { index: 1, key: "b".into(), value: post("B") },
        ]).unwrap();
        let event = receiver.recv().unwrap();
        assert_eq!(event.revision, 1);
        assert_eq!(event.operations.len(), 2);
        assert!(matches!(&event.operations[0], QxCollectionOperation::Insert { index: 0, .. }));
    }

    #[test]
    fn failed_batch_rolls_back_data_revision_and_notifications() {
        let mut collection = QxCollection::new();
        collection.push("a", post("A")).unwrap();
        let receiver = collection.subscribe();
        let before = collection.snapshot();
        let revision = collection.revision();
        let result = collection.apply(vec![
            QxCollectionOperation::Insert { index: 1, key: "b".into(), value: post("B") },
            QxCollectionOperation::Insert { index: 2, key: "a".into(), value: post("Duplicate") },
        ]);
        assert!(result.is_err());
        assert_eq!(collection.snapshot(), before);
        assert_eq!(collection.revision(), revision);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn no_op_updates_and_moves_do_not_advance_revision() {
        let mut collection = QxCollection::new();
        collection.push("a", post("A")).unwrap();
        let revision = collection.revision();
        assert!(!collection.update("a", post("A")).unwrap());
        assert!(!collection.move_to("a", 0).unwrap());
        assert_eq!(collection.revision(), revision);
    }

    #[test]
    fn collection_validates_keys_indexes_counts_and_batch_limits() {
        let mut collection = QxCollection::new();
        assert!(collection.push(" ", post("Bad")).is_err());
        assert!(collection.push("bad\nkey", post("Bad")).is_err());
        assert!(collection.apply(vec![QxCollectionOperation::Insert {
            index: 1, key: "first".into(), value: post("Bad")
        }]).is_err());
        assert!(collection.apply(vec![QxCollectionOperation::Insert {
            index: 0, key: "ok".repeat(MAX_COLLECTION_KEY_BYTES), value: post("Bad")
        }]).is_err());
        assert!(collection.apply(vec![QxCollectionOperation::Clear; MAX_COLLECTION_BATCH_OPERATIONS + 1]).is_err());
        assert!(collection.update("missing", post("Nope")).is_err());
        assert!(collection.remove("missing").is_err());
        assert!(collection.move_to("missing", 0).is_err());
    }

    #[test]
    fn collection_window_returns_only_the_requested_visible_range() {
        let mut collection = QxCollection::new();
        for index in 0..20 {
            collection.push(format!("post-{index}"), post("Post")).unwrap();
        }
        let visible = collection.window(7, 12).unwrap();
        assert_eq!(visible.len(), 5);
        assert_eq!(visible[0].key, "post-7");
        assert_eq!(visible[4].key, "post-11");
        assert!(collection.window(12, 7).is_err());
        assert!(collection.window(0, 21).is_err());
    }

    #[test]
    fn clear_resets_key_index_and_collection_can_be_reused() {
        let mut collection = QxCollection::new();
        collection.push("one", post("One")).unwrap();
        collection.push("two", post("Two")).unwrap();
        assert!(collection.clear().unwrap());
        assert!(collection.is_empty());
        assert_eq!(collection.index_of("one"), None);
        assert_eq!(collection.index_of("two"), None);
        assert!(!collection.clear().unwrap());
        collection.push("one", post("New One")).unwrap();
        assert_eq!(collection.index_of("one"), Some(0));
        assert_eq!(collection.get("one").unwrap().title, "New One");
    }

    #[test]
    fn collection_reads_typed_rows_from_the_virtual_list_window() {
        let mut collection = QxCollection::new();
        for index in 0..100 {
            collection.push(format!("post-{index}"), post(&format!("Post {index}"))).unwrap();
        }
        let mut list = crate::qx_ui::QxVirtualList::new(100, 20.0, 100.0, 1).unwrap();
        list.set_scroll_offset(140.0).unwrap();
        let rows = collection.visible_window(&list).unwrap();
        assert_eq!(rows.first().unwrap().key, "post-6");
        assert_eq!(rows.last().unwrap().key, "post-12");
        assert_eq!(rows.len(), 7);
    }

    #[test]
    fn collection_snapshots_are_isolated_from_mutations() {
        let mut collection = QxCollection::new();
        collection.push("a", post("A")).unwrap();
        let snapshot = collection.snapshot();
        collection.update("a", post("B")).unwrap();
        assert_eq!(snapshot[0].value.title, "A");
        assert_eq!(collection.get("a").unwrap().title, "B");
    }
}
