//! A small thread pool for inference: one parallel step at a time, workers spin between steps (a model runs
//! hundreds of short steps in a row, and waking sleeping threads would cost more than the steps), and go to sleep
//! after a few milliseconds without work. Work is handed out by an atomic ticket (generation << 32 | index), so a
//! worker that wakes late can never run a task of a finished step.

use std::cell::{Cell, UnsafeCell};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

type Task = dyn Fn(usize) + Sync;

struct Shared {
    f: UnsafeCell<*const Task>,
    n: AtomicUsize,
    ticket: AtomicU64,
    done: AtomicUsize,
    stop: AtomicBool,
    sleepers: AtomicUsize,
    lock: Mutex<()>,
    wake: Condvar,
}

unsafe impl Sync for Shared {}
unsafe impl Send for Shared {}

pub struct Pool {
    shared: Arc<Shared>,
    threads: usize,
    handles: Vec<JoinHandle<()>>,
    genr: Mutex<u64>, // also serialises callers
}

const SPIN: Duration = Duration::from_millis(3);

impl Pool {
    pub fn new(threads: usize) -> Arc<Pool> {
        let threads = threads.max(1);
        let shared = Arc::new(Shared {
            f: UnsafeCell::new(std::ptr::null::<fn(usize)>() as *const Task),
            n: AtomicUsize::new(0),
            ticket: AtomicU64::new(0),
            done: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            sleepers: AtomicUsize::new(0),
            lock: Mutex::new(()),
            wake: Condvar::new(),
        });
        let mut handles = vec![];
        for i in 1..threads {
            let s = shared.clone();
            handles.push(std::thread::Builder::new().name(format!("samehasr-{i}")).spawn(move || worker(s)).unwrap());
        }
        Arc::new(Pool { shared, threads, handles, genr: Mutex::new(0) })
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Runs f(0..n) over the pool's threads (the caller works too) and returns when all are done.
    pub fn run(&self, n: usize, f: &(dyn Fn(usize) + Sync)) {
        if n == 0 {
            return;
        }
        if n == 1 || self.threads == 1 {
            for i in 0..n {
                f(i);
            }
            return;
        }
        let mut g = self.genr.lock().unwrap();
        *g += 1;
        let genr = *g;
        let s = &*self.shared;
        // Close the last step's tickets first: a worker that read one just before that step ended (its index then
        // past the old count) must not take it once the count below is the new step's, nor run the new step's task
        // under an old ticket (at 32 threads that ran task n of a step with n tasks).
        s.ticket.store(((genr - 1) << 32) | 0xFFFF_FFFF, Ordering::SeqCst);
        unsafe {
            // (the borrow lives until this function returns, after every task has finished)
            *s.f.get() = std::mem::transmute::<&(dyn Fn(usize) + Sync), &'static (dyn Fn(usize) + Sync)>(f) as *const Task;
        }
        s.n.store(n, Ordering::Relaxed);
        s.done.store(0, Ordering::Relaxed);
        s.ticket.store(genr << 32, Ordering::Release);
        if s.sleepers.load(Ordering::Acquire) > 0 {
            let _l = s.lock.lock().unwrap();
            s.wake.notify_all();
        }
        claim(s, genr);
        while s.done.load(Ordering::Acquire) < n {
            std::hint::spin_loop();
        }
        drop(g);
    }
}

fn claim(s: &Shared, genr: u64) {
    loop {
        let t = s.ticket.load(Ordering::Acquire);
        if t >> 32 != genr {
            return;
        }
        let i = (t & 0xFFFF_FFFF) as usize;
        if i >= s.n.load(Ordering::Relaxed) {
            return;
        }
        if s.ticket.compare_exchange_weak(t, t + 1, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            let f = unsafe { &**s.f.get() };
            f(i);
            s.done.fetch_add(1, Ordering::Release);
        }
    }
}

fn worker(s: Arc<Shared>) {
    let mut seen = 0u64;
    loop {
        let mut idle = Instant::now();
        let mut spins = 0u32;
        let genr = loop {
            if s.stop.load(Ordering::Relaxed) {
                return;
            }
            let g = s.ticket.load(Ordering::Acquire) >> 32;
            if g != seen {
                break g;
            }
            spins += 1;
            if spins % 1024 == 0 && idle.elapsed() > SPIN {
                // sleep until the next step
                let l = s.lock.lock().unwrap();
                s.sleepers.fetch_add(1, Ordering::AcqRel);
                let g2 = s.ticket.load(Ordering::Acquire) >> 32;
                if g2 == seen && !s.stop.load(Ordering::Relaxed) {
                    let _l = s.wake.wait_timeout(l, Duration::from_millis(200)).unwrap();
                }
                s.sleepers.fetch_sub(1, Ordering::AcqRel);
                idle = Instant::now();
                spins = 0;
            } else {
                std::hint::spin_loop();
            }
        };
        seen = genr;
        claim(&s, genr);
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        {
            let _l = self.shared.lock.lock().unwrap();
            self.shared.wake.notify_all();
        }
        for h in self.handles.drain(..) {
            let _ = h.join();
        }
    }
}

thread_local! {
    static CURRENT: Cell<*const Pool> = const { Cell::new(std::ptr::null()) };
}

/// Runs `f` with `pool` as the pool the kernels use on this thread.
pub fn with_pool<R>(pool: &Arc<Pool>, f: impl FnOnce() -> R) -> R {
    let prev = CURRENT.with(|c| c.replace(Arc::as_ptr(pool)));
    struct Reset(*const Pool);
    impl Drop for Reset {
        fn drop(&mut self) {
            CURRENT.with(|c| c.set(self.0));
        }
    }
    let _r = Reset(prev);
    f()
}

/// f(0..n) in parallel on the current pool (or in turn when there is none).
pub fn par_for(n: usize, f: impl Fn(usize) + Sync) {
    let p = CURRENT.with(|c| c.get());
    if p.is_null() || n <= 1 {
        for i in 0..n {
            f(i);
        }
    } else {
        unsafe { (*p).run(n, &f) };
    }
}

pub fn threads() -> usize {
    let p = CURRENT.with(|c| c.get());
    if p.is_null() { 1 } else { unsafe { (*p).threads() } }
}

/// A slice that tasks write to in disjoint parts.
#[derive(Clone, Copy)]
pub struct Out<T> {
    p: *mut T,
    len: usize,
}
unsafe impl<T> Send for Out<T> {}
unsafe impl<T> Sync for Out<T> {}

impl<T> Out<T> {
    pub fn new(s: &mut [T]) -> Out<T> {
        Out { p: s.as_mut_ptr(), len: s.len() }
    }
    /// The caller makes sure no two tasks take overlapping parts.
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn part(&self, start: usize, len: usize) -> &mut [T] {
        assert!(start + len <= self.len);
        unsafe { std::slice::from_raw_parts_mut(self.p.add(start), len) }
    }
}
