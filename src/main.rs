use std::collections::VecDeque;
use std::error::Error;
use std::sync::{Arc, Mutex};

/// Trait must be Send so `Box<dyn Register + Send>` is Send.
pub trait Register: Send + 'static {
    /// Object-safe: take ownership via boxed self.
    fn run(self: Box<Self>) -> Result<(), Box<dyn Error + Send + Sync>>;
}

struct HookList {
    // store trait objects that are Send
    hooks: Mutex<VecDeque<Box<dyn Register + Send>>>,
}

impl HookList {
    fn new() -> Self {
        Self {
            hooks: Mutex::new(VecDeque::new()),
        }
    }

    fn push(&self, hook: Box<dyn Register + Send>) {
        self.hooks.lock().unwrap().push_back(hook);
    }

    /// Pop one hook if available (returns outside the lock)
    fn pop_one(&self) -> Option<Box<dyn Register + Send>> {
        let mut q = self.hooks.lock().unwrap();
        q.pop_front()
    }

    /// Drain all hooks into a Vec (used when marking ready).
    fn drain_all(&self) -> Vec<Box<dyn Register + Send>> {
        let mut q = self.hooks.lock().unwrap();
        q.drain(..).collect()
    }
}

#[derive(PartialEq, Eq)]
enum ServiceState {
    Running,
    Ready,
}

fn register_hooks<H: Register + 'static>(
    list: Arc<HookList>,
    hook: H,
    state: Arc<Mutex<ServiceState>>,
) {
    // Check state while holding the state lock
    let st = state.lock().unwrap();
    if *st == ServiceState::Running {
        // still running -> store for later
        drop(st);
        list.push(Box::new(hook));
    } else {
        // already ready -> run immediately (outside lock)
        drop(st);
        Box::new(hook).run().unwrap();
    }
}

fn run_hooks_once(list: &HookList) {
    // drain and run all hooks without holding the queue lock while running
    loop {
        let hook_opt = list.pop_one();
        match hook_opt {
            Some(h) => {
                // run outside the lock
                let _ = h.run();
            }
            None => break,
        }
    }
}

fn mark_service_ready(state: Arc<Mutex<ServiceState>>, list: &HookList) {
    {
        let mut st = state.lock().unwrap();
        if *st == ServiceState::Ready {
            // idempotent
            return;
        }
        *st = ServiceState::Ready;
    } // drop lock
    // run any queued hooks
    run_hooks_once(list);
}

/* -------------------
   Example hooks
-------------------- */

struct Hook1 {
    name: String,
}
struct Hook2 {
    name: String,
}
struct Hook3 {
    name: String,
}

impl Register for Hook1 {
    fn run(self: Box<Self>) -> Result<(), Box<dyn Error + Send + Sync>> {
        println!("Running {}", self.name);
        Ok(())
    }
}
impl Register for Hook2 {
    fn run(self: Box<Self>) -> Result<(), Box<dyn Error + Send + Sync>> {
        println!("Running {}", self.name);
        Ok(())
    }
}
impl Register for Hook3 {
    fn run(self: Box<Self>) -> Result<(), Box<dyn Error + Send + Sync>> {
        println!("Running {}", self.name);
        Ok(())
    }
}

fn main() {
    let state = Arc::new(Mutex::new(ServiceState::Running));
    let hook_list = Arc::new(HookList::new());

    // spawn threads - use `move` so clones are moved into the closure
    let l1 = Arc::clone(&hook_list);
    let s1 = Arc::clone(&state);
    let handle1 = std::thread::spawn(move || {
        let hook = Hook1 {
            name: String::from("hook1"),
        };
        register_hooks(l1, hook, s1);
    });

    let l2 = Arc::clone(&hook_list);
    let s2 = Arc::clone(&state);
    let handle2 = std::thread::spawn(move || {
        let hook = Hook2 {
            name: String::from("hook2"),
        };
        register_hooks(l2, hook, s2);
    });

    // mark ready (runs queued hooks)
    mark_service_ready(state.clone(), &hook_list);

    // register after ready -> runs immediately
    let hook = Hook3 {
        name: String::from("hook3"),
    };
    register_hooks(hook_list.clone(), hook, state.clone());

    handle1.join().unwrap();
    handle2.join().unwrap();
}
