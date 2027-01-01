//! One fixed deadline per distinct key. No timer or work queue for duplicates.
use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex},
    time::Duration,
};
pub(super) const WINDOW: Duration = Duration::from_secs(2);
const LIMIT: usize = 64;
pub(super) type Groups<K> = Arc<Mutex<HashMap<K, u32>>>;

pub(super) fn enqueue<K, F>(
    groups: &Groups<K>,
    key: K,
    flush: impl FnOnce(K, u32) -> F + Send + 'static,
) -> Result<(), ()>
where
    K: Hash + Eq + Clone + Send + 'static,
    F: Future<Output = ()> + Send + 'static,
{
    let mut pending = groups.lock().unwrap();
    if let Some(count) = pending.get_mut(&key) {
        *count = count.saturating_add(1);
        return Ok(());
    }
    if pending.len() >= LIMIT {
        return Err(());
    }
    pending.insert(key.clone(), 1);
    let groups = groups.clone();
    tokio::spawn(async move {
        tokio::time::sleep(WINDOW).await;
        let count = groups.lock().unwrap().remove(&key).unwrap();
        flush(key, count).await;
    });
    Ok(())
}

#[test]
fn full_queue_still_accepts_duplicates() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let groups = Groups::default();
            for key in 0..LIMIT {
                enqueue(&groups, key, |_, _| async {}).unwrap();
            }
            assert!(enqueue(&groups, LIMIT, |_, _| async {}).is_err());
            enqueue(&groups, 0, |_, _| async {}).unwrap();
            assert_eq!(groups.lock().unwrap()[&0], 2);
        });
}
