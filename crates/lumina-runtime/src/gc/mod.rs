//! Generational garbage collection for Lumina runtime objects.
//!
//! - **Young generation (nursery)**: copying collection into to-space. Each
//!   [`Gc<T>`] handle points to a stable slot holding the current object
//!   pointer, so copying an object (moving its `Box<T>` payload without a
//!   bitwise copy) transparently updates every handle without requiring
//!   `T: Clone` or invalidating references.
//! - **Old generation**: incremental mark-and-sweep with an incremental-update
//!   write barrier ([`Heap::write_barrier`]) and promotion after surviving
//!   [`PROMOTION_AGE`] minor collections.
//!
//! Collection is stop-the-world and runs only at safe points chosen by the
//! interpreter (never while a `RefCell` borrow inside a heap object is active).

use std::alloc::{dealloc, Layout};
use std::cell::Cell;
use std::fmt;
use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr::{read, NonNull};

/// Minimum heap size before a collection can lower the threshold.
const MIN_THRESHOLD: usize = 1024 * 1024;

/// Nursery size that triggers a minor (copying) collection.
const NURSERY_THRESHOLD: usize = 256 * 1024;

/// Number of minor collections an object survives before promotion to old.
const PROMOTION_AGE: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Generation {
    Young,
    Old,
}

/// Common header stored at the start of every GC allocation.
#[repr(C)]
struct GcBoxHeader {
    marked: Cell<bool>,
    generation: Cell<Generation>,
    age: Cell<u8>,
    is_static: Cell<bool>,
    trace_fn: unsafe fn(NonNull<()>, &mut Tracer<'_>),
}

/// A GC allocation holding user data behind a mark bit and trace function.
/// `data` is boxed separately so a copying collector can move its ownership
/// without bitwise-copying arbitrary Rust types.
#[repr(C)]
struct GcBox<T: 'static> {
    header: GcBoxHeader,
    data: Box<T>,
}

/// Stable indirection slot: `Gc<T>` handles point here, and copying collection
/// updates `ptr` so all existing handles stay valid.
#[repr(C)]
struct GcSlot<T: 'static> {
    ptr: NonNull<GcBox<T>>,
}

/// Type-erased ownership record kept by [`Heap`].
struct GcBoxPtr {
    slot: NonNull<()>,
    ptr: NonNull<()>,
    drop_fn: unsafe fn(NonNull<()>, NonNull<()>),
    move_fn: unsafe fn(NonNull<()>) -> NonNull<()>,
    update_slot_fn: unsafe fn(NonNull<()>, NonNull<()>),
    size: usize,
    generation: Generation,
}

/// A non-owning handle to a GC-managed value of type `T`.
///
/// Cloning copies the slot pointer without incrementing any reference count,
/// so cycles of `Gc` handles do not keep each other alive.
pub struct Gc<T: 'static> {
    slot: NonNull<GcSlot<T>>,
    _marker: PhantomData<T>,
}

impl<T: 'static> Gc<T> {
    /// Allocates `data` in `heap` and returns a handle to it.
    ///
    /// # Examples
    /// ```
    /// use lumina_runtime::{Gc, GcTrace, Heap, Tracer};
    ///
    /// struct Leaf(i32);
    /// impl GcTrace for Leaf {
    ///     fn trace(&self, _: &mut Tracer<'_>) {}
    /// }
    /// let mut heap = Heap::new();
    /// let handle = Gc::new(&mut heap, Leaf(42));
    /// assert_eq!(handle.0, 42);
    /// ```
    pub fn new(heap: &mut Heap, data: T) -> Self
    where
        T: GcTrace,
    {
        heap.alloc(data)
    }

    /// Allocates an unmanaged handle outside an interpreter heap.
    ///
    /// The allocation is intentionally kept alive for the process lifetime.
    /// Use [`Gc::new`] or [`Heap::alloc`] for values created by executing a
    /// program; this constructor is intended for test fixtures and embedders.
    pub fn new_static(data: T) -> Self
    where
        T: GcTrace,
    {
        let boxed = Box::new(GcBox {
            header: GcBoxHeader {
                marked: Cell::new(false),
                generation: Cell::new(Generation::Old),
                age: Cell::new(PROMOTION_AGE),
                is_static: Cell::new(true),
                trace_fn: trace_box::<T>,
            },
            data: Box::new(data),
        });
        let ptr = NonNull::from(Box::leak(boxed));
        let slot = NonNull::from(Box::leak(Box::new(GcSlot { ptr })));
        Self {
            slot,
            _marker: PhantomData,
        }
    }

    /// Returns whether `self` and `other` point to the same allocation.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        self.slot == other.slot
    }
}

impl<T: 'static> Clone for Gc<T> {
    fn clone(&self) -> Self {
        Self {
            slot: self.slot,
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> std::ops::Deref for Gc<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        // SAFETY: `Heap` owns the slot and its target allocation and never
        // frees either while a `Gc` handle may still be reachable. Copying
        // collection updates the slot's pointer before freeing the from-space
        // shell, so the dereferenced `Box<T>` always points to live data.
        unsafe { &(*(*self.slot.as_ptr()).ptr.as_ptr()).data }
    }
}

impl<T: 'static> Drop for Gc<T> {
    fn drop(&mut self) {
        // Ownership belongs to `Heap`; dropping a handle is a no-op.
    }
}

impl<T: fmt::Debug + 'static> fmt::Debug for Gc<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}

impl<T: PartialEq + 'static> PartialEq for Gc<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: Eq + 'static> Eq for Gc<T> {}

/// Types that can expose their outgoing GC pointers to a [`Tracer`].
pub trait GcTrace {
    /// Visits every GC-managed child reference stored inside `self`.
    fn trace(&self, tracer: &mut Tracer<'_>);
}

impl<T: GcTrace + 'static> GcTrace for Gc<T> {
    fn trace(&self, tracer: &mut Tracer<'_>) {
        tracer.mark(self);
    }
}

/// Traverses reachable GC allocations during a collection.
pub struct Tracer<'a> {
    queue: Vec<NonNull<()>>,
    _marker: PhantomData<&'a mut Heap>,
}

impl<'a> Tracer<'a> {
    fn new() -> Self {
        Self {
            queue: Vec::new(),
            _marker: PhantomData,
        }
    }

    /// Marks the object referenced by `gc` if it has not been marked yet.
    pub fn mark<T: 'static>(&mut self, gc: &Gc<T>) {
        let ptr = target_ptr(gc);
        let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
        // Static roots live outside `Heap`, so their `marked` bit is not reset
        // between collection phases; they must always be traced.
        if !header.is_static.get() && header.marked.get() {
            return;
        }
        header.marked.set(true);
        self.queue.push(ptr);
    }

    fn drain(&mut self) {
        while let Some(ptr) = self.queue.pop() {
            let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
            unsafe { (header.trace_fn)(ptr, self) };
        }
    }

    fn into_queue(self) -> Vec<NonNull<()>> {
        self.queue
    }
}

fn target_ptr<T: 'static>(gc: &Gc<T>) -> NonNull<()> {
    unsafe { (*gc.slot.as_ptr()).ptr.cast::<()>() }
}

unsafe fn trace_box<T: GcTrace + 'static>(ptr: NonNull<()>, tracer: &mut Tracer<'_>) {
    let box_ptr = ptr.cast::<GcBox<T>>().as_ptr();
    (*box_ptr).data.trace(tracer);
}

unsafe fn drop_slot_and_box<T: 'static>(slot: NonNull<()>, ptr: NonNull<()>) {
    drop(Box::from_raw(ptr.cast::<GcBox<T>>().as_ptr()));
    drop(Box::from_raw(slot.cast::<GcSlot<T>>().as_ptr()));
}

unsafe fn update_slot<T: 'static>(slot: NonNull<()>, ptr: NonNull<()>) {
    (*slot.cast::<GcSlot<T>>().as_ptr()).ptr = ptr.cast::<GcBox<T>>();
}

/// Moves `GcBox<T>` to a fresh allocation by transferring `Box<T>` ownership
/// (no bitwise copy of `T`), returning the new `GcBox` pointer.
unsafe fn move_box<T: 'static>(old: NonNull<()>) -> NonNull<()> {
    let old_box = old.cast::<GcBox<T>>().as_ptr();
    let old_header = &(*old_box).header;
    let data = read(&(*old_box).data);
    // Deallocate only the from-space shell; the moved `Box<T>` is not dropped.
    dealloc(old.cast::<u8>().as_ptr(), Layout::new::<GcBox<T>>());
    let new_box = Box::leak(Box::new(GcBox {
        header: GcBoxHeader {
            marked: Cell::new(old_header.marked.get()),
            generation: Cell::new(old_header.generation.get()),
            age: Cell::new(old_header.age.get()),
            is_static: Cell::new(old_header.is_static.get()),
            trace_fn: old_header.trace_fn,
        },
        data,
    }));
    NonNull::from(new_box).cast::<()>()
}

/// In-progress incremental mark phase for the old generation.
struct IncrementalMark {
    queue: Vec<NonNull<()>>,
}

/// Owns GC-managed allocations and runs generational collections.
pub struct Heap {
    objects: Vec<GcBoxPtr>,
    nursery_bytes: usize,
    bytes_allocated: usize,
    threshold: usize,
    minor_collections: usize,
    major_collections: usize,
    incremental: Option<IncrementalMark>,
}

impl Default for Heap {
    fn default() -> Self {
        Self::new()
    }
}

impl Heap {
    /// Creates an empty heap with a 1 MiB initial collection threshold.
    pub fn new() -> Self {
        Self::with_threshold(MIN_THRESHOLD)
    }

    /// Creates an empty heap with a custom initial `threshold` in bytes.
    pub fn with_threshold(threshold: usize) -> Self {
        Self {
            objects: Vec::new(),
            nursery_bytes: 0,
            bytes_allocated: 0,
            threshold: threshold.max(1),
            minor_collections: 0,
            major_collections: 0,
            incremental: None,
        }
    }

    /// Allocates `data` in the young generation and returns a handle to it.
    pub fn alloc<T: GcTrace + 'static>(&mut self, data: T) -> Gc<T> {
        let size = size_of::<GcBox<T>>() + size_of::<GcSlot<T>>();
        let boxed = Box::new(GcBox {
            header: GcBoxHeader {
                marked: Cell::new(false),
                generation: Cell::new(Generation::Young),
                age: Cell::new(0),
                is_static: Cell::new(false),
                trace_fn: trace_box::<T>,
            },
            data: Box::new(data),
        });
        let ptr = NonNull::from(Box::leak(boxed));
        let slot = NonNull::from(Box::leak(Box::new(GcSlot { ptr })));
        self.objects.push(GcBoxPtr {
            slot: slot.cast::<()>(),
            ptr: ptr.cast::<()>(),
            drop_fn: drop_slot_and_box::<T>,
            move_fn: move_box::<T>,
            update_slot_fn: update_slot::<T>,
            size,
            generation: Generation::Young,
        });
        self.bytes_allocated += size;
        self.nursery_bytes += size;
        Gc {
            slot,
            _marker: PhantomData,
        }
    }

    /// Estimated number of bytes held by live GC allocations.
    pub fn bytes_allocated(&self) -> usize {
        self.bytes_allocated
    }

    /// Number of live GC allocations.
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Current collection threshold in bytes.
    pub fn threshold(&self) -> usize {
        self.threshold
    }

    /// Whether a collection should be triggered by the interpreter.
    pub fn should_collect(&self) -> bool {
        self.bytes_allocated >= self.threshold || self.nursery_bytes >= NURSERY_THRESHOLD
    }

    /// Number of completed GC cycles performed by this heap.
    ///
    /// A cycle may internally run a copying minor collection followed by an
    /// incremental mark-and-sweep of the old generation; both are counted
    /// separately by [`Heap::minor_collection_count`] and
    /// [`Heap::major_collection_count`].
    pub fn collection_count(&self) -> usize {
        self.major_collections
    }

    /// Number of young-generation copying collections.
    pub fn minor_collection_count(&self) -> usize {
        self.minor_collections
    }

    /// Number of old-generation mark-and-sweep collections.
    pub fn major_collection_count(&self) -> usize {
        self.major_collections
    }

    /// Number of objects currently in the young generation.
    pub fn young_object_count(&self) -> usize {
        self.objects
            .iter()
            .filter(|entry| entry.generation == Generation::Young)
            .count()
    }

    /// Number of objects currently in the old generation.
    pub fn old_object_count(&self) -> usize {
        self.objects.len() - self.young_object_count()
    }

    /// Whether an incremental old-generation mark is currently in progress.
    pub fn incremental_active(&self) -> bool {
        self.incremental.is_some()
    }

    /// Incremental-update write barrier.
    ///
    /// During an incremental old-generation mark, re-marks `target` so a new
    /// reference from an already-scanned object cannot be missed. Call this
    /// after storing a GC reference into a field of an old object.
    pub fn write_barrier<T: 'static>(&mut self, target: &Gc<T>) {
        let ptr = target_ptr(target);
        let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
        if self.incremental.is_some() && !header.marked.get() {
            header.marked.set(true);
            if let Some(state) = self.incremental.as_mut() {
                state.queue.push(ptr);
            }
        }
    }

    /// Runs a full generational collection: copying minor collection followed
    /// by incremental mark-and-sweep of the old generation.
    ///
    /// Every object reachable from `roots` survives; all others are dropped.
    pub fn collect<R: GcTrace>(&mut self, roots: &[R]) {
        if self.young_object_count() > 0 {
            self.collect_young(roots);
        }
        self.collect_old(roots);
    }

    /// Advances an incremental old-generation mark by up to `budget` objects.
    ///
    /// Returns `true` when the mark phase completed and sweeping was performed.
    /// [`Heap::write_barrier`] must be called for old-object field writes while
    /// `false` is returned.
    pub fn collect_incremental<R: GcTrace>(&mut self, roots: &[R], budget: usize) -> bool {
        if self.incremental.is_none() {
            self.begin_old_mark(roots);
        }
        for _ in 0..budget {
            let ptr = match self
                .incremental
                .as_mut()
                .and_then(|state| state.queue.pop())
            {
                Some(ptr) => ptr,
                None => {
                    self.incremental = None;
                    self.sweep();
                    return true;
                }
            };
            let mut tracer = Tracer::new();
            let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
            unsafe { (header.trace_fn)(ptr, &mut tracer) };
            let discovered = tracer.into_queue();
            if let Some(state) = self.incremental.as_mut() {
                state.queue.extend(discovered);
                if state.queue.is_empty() {
                    self.incremental = None;
                    self.sweep();
                    return true;
                }
            }
        }
        false
    }

    /// Frees every allocation in this heap, used when dropping the heap.
    pub fn clear(&mut self) {
        self.sweep();
    }

    /// Copying collection of the young generation (semispace via slot updates).
    fn collect_young<R: GcTrace>(&mut self, roots: &[R]) {
        for entry in &self.objects {
            if entry.generation == Generation::Young {
                let header = unsafe { &(*entry.ptr.cast::<GcBoxHeader>().as_ptr()) };
                header.marked.set(false);
            }
        }
        let mut tracer = Tracer::new();
        for root in roots {
            root.trace(&mut tracer);
        }
        // Conservative old-to-young root scan: keeps `Gc<T>` field writes safe
        // without requiring every Rust struct field assignment to pass through
        // an interpreter-level barrier.
        let old_ptrs: Vec<NonNull<()>> = self
            .objects
            .iter()
            .filter(|entry| entry.generation == Generation::Old)
            .map(|entry| entry.ptr)
            .collect();
        for ptr in old_ptrs {
            let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
            unsafe { (header.trace_fn)(ptr, &mut tracer) };
        }
        tracer.drain();

        let mut to_space: Vec<GcBoxPtr> = Vec::new();
        let mut remaining: Vec<GcBoxPtr> = Vec::with_capacity(self.objects.len());
        for mut entry in self.objects.drain(..) {
            if entry.generation != Generation::Young {
                remaining.push(entry);
                continue;
            }
            let header = unsafe { &(*entry.ptr.cast::<GcBoxHeader>().as_ptr()) };
            if !header.marked.get() {
                unsafe { (entry.drop_fn)(entry.slot, entry.ptr) };
                self.bytes_allocated = self.bytes_allocated.saturating_sub(entry.size);
                self.nursery_bytes = self.nursery_bytes.saturating_sub(entry.size);
                continue;
            }
            let new_ptr = unsafe { (entry.move_fn)(entry.ptr) };
            let new_header = unsafe { &(*new_ptr.cast::<GcBoxHeader>().as_ptr()) };
            let age = new_header.age.get().saturating_add(1);
            let generation = if age >= PROMOTION_AGE {
                Generation::Old
            } else {
                Generation::Young
            };
            new_header.age.set(age);
            new_header.generation.set(generation);
            unsafe { (entry.update_slot_fn)(entry.slot, new_ptr) };
            entry.ptr = new_ptr;
            entry.generation = generation;
            if generation == Generation::Young {
                to_space.push(entry);
            } else {
                remaining.push(entry);
            }
        }
        self.nursery_bytes = to_space.iter().map(|entry| entry.size).sum();
        remaining.extend(to_space);
        self.objects = remaining;
        self.minor_collections += 1;
    }

    fn begin_old_mark<R: GcTrace>(&mut self, roots: &[R]) {
        for entry in &self.objects {
            let header = unsafe { &(*entry.ptr.cast::<GcBoxHeader>().as_ptr()) };
            header.marked.set(false);
        }
        let mut tracer = Tracer::new();
        for root in roots {
            root.trace(&mut tracer);
        }
        self.incremental = Some(IncrementalMark {
            queue: tracer.into_queue(),
        });
    }

    fn collect_old<R: GcTrace>(&mut self, roots: &[R]) {
        self.begin_old_mark(roots);
        while let Some(state) = self.incremental.as_mut() {
            let Some(ptr) = state.queue.pop() else {
                self.incremental = None;
                break;
            };
            let mut tracer = Tracer::new();
            let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
            unsafe { (header.trace_fn)(ptr, &mut tracer) };
            let discovered = tracer.into_queue();
            if let Some(state) = self.incremental.as_mut() {
                state.queue.extend(discovered);
            }
        }
        self.sweep();
    }

    fn sweep(&mut self) {
        let mut retained = Vec::with_capacity(self.objects.len());
        for entry in self.objects.drain(..) {
            let header = unsafe { &(*entry.ptr.cast::<GcBoxHeader>().as_ptr()) };
            if header.marked.get() {
                retained.push(entry);
            } else {
                unsafe { (entry.drop_fn)(entry.slot, entry.ptr) };
                self.bytes_allocated = self.bytes_allocated.saturating_sub(entry.size);
                self.nursery_bytes = self.nursery_bytes.saturating_sub(entry.size);
            }
        }
        self.objects = retained;
        self.major_collections += 1;
        self.threshold = self.bytes_allocated.saturating_mul(2).max(MIN_THRESHOLD);
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct TestObj {
        value: i32,
        next: RefCell<Option<Gc<TestObj>>>,
        drop_flag: Rc<Cell<bool>>,
    }

    impl TestObj {
        fn new(value: i32) -> Self {
            Self {
                value,
                next: RefCell::new(None),
                drop_flag: Rc::new(Cell::new(false)),
            }
        }
    }

    impl GcTrace for TestObj {
        fn trace(&self, tracer: &mut Tracer<'_>) {
            if let Some(next) = self.next.borrow().as_ref() {
                tracer.mark(next);
            }
        }
    }

    impl Drop for TestObj {
        fn drop(&mut self) {
            self.drop_flag.set(true);
        }
    }

    #[test]
    fn test_alloc_and_collect() {
        let mut heap = Heap::with_threshold(4096);
        let live = Gc::new(&mut heap, TestObj::new(7));
        let dead = Gc::new(&mut heap, TestObj::new(9));
        assert_eq!(heap.object_count(), 2);
        let dead_flag = dead.drop_flag.clone();
        heap.collect(std::slice::from_ref(&live));
        assert_eq!(heap.object_count(), 1);
        assert_eq!(live.value, 7);
        assert!(dead_flag.get(), "unreachable object should be dropped");
        heap.collect::<Gc<TestObj>>(&[]);
        assert_eq!(heap.object_count(), 0);
        assert_eq!(heap.bytes_allocated(), 0);
    }

    #[test]
    fn test_cycle_collected() {
        let mut heap = Heap::with_threshold(4096);
        let a = Gc::new(&mut heap, TestObj::new(1));
        let b = Gc::new(&mut heap, TestObj::new(2));
        *a.next.borrow_mut() = Some(b.clone());
        *b.next.borrow_mut() = Some(a.clone());
        assert_eq!(heap.object_count(), 2);
        heap.collect::<Gc<TestObj>>(&[]);
        assert_eq!(heap.object_count(), 0);
        assert_eq!(heap.bytes_allocated(), 0);
    }

    #[test]
    fn test_cycle_retained() {
        let mut heap = Heap::with_threshold(4096);
        let a = Gc::new(&mut heap, TestObj::new(1));
        let b = Gc::new(&mut heap, TestObj::new(2));
        *a.next.borrow_mut() = Some(b.clone());
        *b.next.borrow_mut() = Some(a.clone());
        heap.collect(std::slice::from_ref(&a));
        assert_eq!(heap.object_count(), 2);
        assert_eq!(a.next.borrow().as_ref().unwrap().value, 2);
        assert_eq!(b.next.borrow().as_ref().unwrap().value, 1);
    }

    #[test]
    fn test_clone_does_not_increase_heap_count() {
        let mut heap = Heap::with_threshold(4096);
        let a = Gc::new(&mut heap, TestObj::new(42));
        let b = a.clone();
        assert!(Gc::ptr_eq(&a, &b));
        assert_eq!(heap.object_count(), 1);
        heap.collect::<Gc<TestObj>>(&[]);
        assert_eq!(heap.object_count(), 0);
    }

    #[test]
    fn test_threshold_grows_after_collection() {
        let mut heap = Heap::with_threshold(64);
        for value in 0..20 {
            let _ = Gc::new(&mut heap, TestObj::new(value));
        }
        assert!(heap.should_collect());
        let before = heap.bytes_allocated();
        heap.collect::<Gc<TestObj>>(&[]);
        assert_eq!(heap.bytes_allocated(), 0);
        assert!(heap.threshold() >= MIN_THRESHOLD);
        assert!(before > 64);
    }

    #[test]
    fn test_static_handle_is_not_freed_by_heap() {
        let mut heap = Heap::with_threshold(64);
        let root = Gc::new_static(TestObj::new(11));
        let child = Gc::new(&mut heap, TestObj::new(22));
        *root.next.borrow_mut() = Some(child);
        heap.collect(std::slice::from_ref(&root));
        assert_eq!(heap.object_count(), 1);
        assert_eq!(root.next.borrow().as_ref().unwrap().value, 22);
    }

    #[test]
    fn test_copying_minor_collection_keeps_handles_valid() {
        let mut heap = Heap::with_threshold(MIN_THRESHOLD);
        let root = Gc::new(&mut heap, TestObj::new(1));
        let child = Gc::new(&mut heap, TestObj::new(2));
        *root.next.borrow_mut() = Some(child.clone());
        let dead_flag = Gc::new(&mut heap, TestObj::new(99)).drop_flag.clone();
        assert_eq!(heap.young_object_count(), 3);
        heap.collect(std::slice::from_ref(&root));
        assert_eq!(heap.minor_collection_count(), 1);
        assert_eq!(root.value, 1);
        assert_eq!(child.value, 2);
        assert_ne!(target_ptr(&root), NonNull::dangling());
        assert_eq!(root.next.borrow().as_ref().unwrap().value, 2);
        assert!(dead_flag.get());
    }

    #[test]
    fn test_promotion_after_two_minor_collections() {
        let mut heap = Heap::with_threshold(MIN_THRESHOLD);
        let root = Gc::new(&mut heap, TestObj::new(5));
        heap.collect(std::slice::from_ref(&root));
        assert_eq!(heap.young_object_count(), 1);
        assert_eq!(heap.old_object_count(), 0);
        heap.collect(std::slice::from_ref(&root));
        assert_eq!(heap.young_object_count(), 0);
        assert_eq!(heap.old_object_count(), 1);
        assert_eq!(root.value, 5);
    }

    #[test]
    fn test_incremental_mark_and_write_barrier() {
        let mut heap = Heap::with_threshold(MIN_THRESHOLD);
        let root = Gc::new(&mut heap, TestObj::new(10));
        // Promote `root` to old generation.
        heap.collect(std::slice::from_ref(&root));
        heap.collect(std::slice::from_ref(&root));
        assert_eq!(heap.old_object_count(), 1);

        let child = Gc::new(&mut heap, TestObj::new(20));
        let child_flag = child.drop_flag.clone();
        // Begin incremental marking without finishing it (root remains queued).
        assert!(!heap.collect_incremental(std::slice::from_ref(&root), 0));
        // New reference written into an old object during incremental marking:
        // the write barrier must keep `child` alive.
        *root.next.borrow_mut() = Some(child.clone());
        heap.write_barrier(&root);
        assert!(heap.collect_incremental(std::slice::from_ref(&root), 10));
        assert_eq!(heap.object_count(), 2);
        assert_eq!(root.next.borrow().as_ref().unwrap().value, 20);
        assert!(!child_flag.get());
    }
}
