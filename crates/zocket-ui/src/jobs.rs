//! Bounded priority job pool (performance plan phase 1).
//!
//! Replaces one `std::thread::spawn` per `background()` call (197 call
//! sites): a fixed set of workers pulls from a priority queue, so a burst
//! of avatar/image/search jobs cannot spawn unbounded threads, and
//! interactive work can jump ahead of background work.
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::{Condvar, Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Priority {
    Background = 0,
    Visible = 1,
    Interactive = 2,
}

type Job = Box<dyn FnOnce() + Send + 'static>;

struct Entry {
    priority: Priority,
    seq: u64,
    job: Job,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.seq == other.seq
    }
}
impl Eq for Entry {}
impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        // Higher priority first; FIFO within a priority.
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

struct Queue {
    heap: BinaryHeap<Entry>,
    seq: u64,
}

fn queue() -> &'static (Mutex<Queue>, Condvar) {
    static QUEUE: OnceLock<(Mutex<Queue>, Condvar)> = OnceLock::new();
    QUEUE.get_or_init(|| {
        (
            Mutex::new(Queue {
                heap: BinaryHeap::new(),
                seq: 0,
            }),
            Condvar::new(),
        )
    })
}

fn ensure_workers() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        // Blocking network/decode jobs: a few more than cores is fine,
        // but bounded. Keep one core for the UI thread.
        let workers = cores.saturating_sub(1).clamp(4, 8);
        for i in 0..workers {
            let _ = std::thread::Builder::new()
                .name(format!("zocket-job-{i}"))
                .spawn(worker);
        }
    });
}

fn worker() {
    loop {
        let entry = {
            let (lock, ready) = queue();
            let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(entry) = queue.heap.pop() {
                    break entry;
                }
                queue = ready.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        (entry.job)();
    }
}

pub fn submit(priority: Priority, job: impl FnOnce() + Send + 'static) {
    ensure_workers();
    let (lock, ready) = queue();
    {
        let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
        queue.seq += 1;
        let seq = queue.seq;
        queue.heap.push(Entry {
            priority,
            seq,
            job: Box::new(job),
        });
    }
    ready.notify_one();
}

/// Run `items` through `f` on scoped threads, at most `cap` at a time,
/// preserving input order in the output. For fan-out inside one job
/// (avatars, images) where each item is an independent blocking fetch.
pub fn parallel_map<T, R>(items: Vec<T>, cap: usize, f: impl Fn(T) -> R + Sync) -> Vec<R>
where
    T: Send,
    R: Send,
{
    if items.len() <= 1 || cap <= 1 {
        return items.into_iter().map(f).collect();
    }
    let cap = cap.min(items.len());
    let mut slots: Vec<Option<R>> = Vec::new();
    slots.resize_with(items.len(), || None);
    let mut iter = items.into_iter().enumerate().peekable();
    while iter.peek().is_some() {
        let chunk: Vec<(usize, T)> = iter.by_ref().take(cap).collect();
        let f = &f;
        let results: Vec<(usize, R)> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .into_iter()
                .map(|(index, item)| scope.spawn(move || (index, f(item))))
                .collect();
            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect()
        });
        for (index, value) in results {
            slots[index] = Some(value);
        }
    }
    slots.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn pool_runs_jobs() {
        let (tx, rx) = mpsc::channel();
        for i in 0..16 {
            let tx = tx.clone();
            submit(Priority::Background, move || {
                let _ = tx.send(i);
            });
        }
        drop(tx);
        let mut got: Vec<i32> = rx.iter().collect();
        got.sort_unstable();
        assert_eq!(got, (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn parallel_map_preserves_order() {
        let out = parallel_map((0..50).collect(), 8, |i| i * 2);
        assert_eq!(out, (0..50).map(|i| i * 2).collect::<Vec<_>>());
    }
}
