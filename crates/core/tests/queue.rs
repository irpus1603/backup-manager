use backup_core::JobQueue;
use uuid::Uuid;

#[test]
fn enqueue_dedups_pending_and_running() {
    let mut q = JobQueue::default();
    let a = Uuid::new_v4();
    assert!(q.enqueue(a));
    assert!(!q.enqueue(a));
    assert_eq!(q.start_next(), Some(a));
    assert!(!q.enqueue(a));
    q.finish(a);
    assert!(q.enqueue(a));
}

#[test]
fn one_at_a_time() {
    let mut q = JobQueue::default();
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    q.enqueue(a);
    q.enqueue(b);
    assert_eq!(q.start_next(), Some(a));
    assert_eq!(q.running(), Some(a));
    assert_eq!(q.start_next(), None);
    assert_eq!(q.pending(), vec![b]);
    q.finish(a);
    assert_eq!(q.start_next(), Some(b));
}

#[test]
fn remove_pending_drops_only_pending() {
    let mut q = JobQueue::default();
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    q.enqueue(a);
    q.enqueue(b);
    q.start_next();
    q.remove_pending(a);
    q.remove_pending(b);
    assert!(q.pending().is_empty());
    assert_eq!(q.running(), Some(a));
}
