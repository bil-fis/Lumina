//! Single-generation mark-sweep garbage collection for Lumina runtime objects.
//!
//! [`Gc<T>`] is a non-owning handle; [`Heap`] owns every allocation and frees
//! unreachable objects during [`Heap::collect`]. Collection is stop-the-world
//! and runs only at safe points chosen by the interpreter (never while a
//! `RefCell` borrow inside a heap object is active).

use std::cell::Cell;
use std::fmt;
use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr::NonNull;

/// Minimum heap size before a collection can lower the threshold.
const MIN_THRESHOLD: usize = 1024 * 1024;

/// Common header stored at the start of every GC allocation.
#[repr(C)]
struct GcBoxHeader {
    marked: Cell<bool>,
    trace_fn: unsafe fn(NonNull<()>, &mut Tracer<'_>),
}

/// A GC allocation holding user data behind a mark bit and trace function.
#[repr(C)]
struct GcBox<T: 'static> {
    header: GcBoxHeader,
    data: T,
}

/// Type-erased ownership record kept by [`Heap`].
struct GcBoxPtr {
    ptr: NonNull<()>,
    drop_fn: unsafe fn(NonNull<()>),
    size: usize,
}

/// A non-owning handle to a GC-managed value of type `T`.
///
/// Cloning copies the pointer without incrementing any reference count, so
/// cycles of `Gc` handles do not keep each other alive.
pub struct Gc<T: 'static> {
    ptr: NonNull<GcBox<T>>,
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
                trace_fn: trace_box::<T>,
            },
            data,
        });
        Self {
            ptr: NonNull::from(Box::leak(boxed)),
            _marker: PhantomData,
        }
    }

    /// Returns whether `self` and `other` point to the same allocation.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        self.ptr == other.ptr
    }
}

impl<T: 'static> Clone for Gc<T> {
    fn clone(&self) -> Self {
        Self {
            ptr: self.ptr,
            _marker: PhantomData,
        }
    }
}

impl<T: 'static> std::ops::Deref for Gc<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        // SAFETY: `Heap` owns the allocation and never frees it while a `Gc`
        // handle may still be reachable during a collection cycle.
        unsafe { &(*self.ptr.as_ptr()).data }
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
        let ptr = gc.ptr.cast::<()>();
        let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
        if !header.marked.get() {
            header.marked.set(true);
            self.queue.push(ptr);
        }
    }

    fn drain(&mut self) {
        while let Some(ptr) = self.queue.pop() {
            let header = unsafe { &(*ptr.cast::<GcBoxHeader>().as_ptr()) };
            unsafe { (header.trace_fn)(ptr, self) };
        }
    }
}

unsafe fn trace_box<T: GcTrace + 'static>(ptr: NonNull<()>, tracer: &mut Tracer<'_>) {
    let box_ptr = ptr.cast::<GcBox<T>>().as_ptr();
    (*box_ptr).data.trace(tracer);
}

unsafe fn drop_box<T: 'static>(ptr: NonNull<()>) {
    drop(Box::from_raw(ptr.cast::<GcBox<T>>().as_ptr()));
}

/// Owns GC-managed allocations and runs mark-sweep collections.
pub struct Heap {
    objects: Vec<GcBoxPtr>,
    bytes_allocated: usize,
    threshold: usize,
    collections: usize,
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
            bytes_allocated: 0,
            threshold: threshold.max(1),
            collections: 0,
        }
    }

    /// Allocates `data` in this heap and returns a handle to it.
    pub fn alloc<T: GcTrace + 'static>(&mut self, data: T) -> Gc<T> {
        let size = size_of::<GcBox<T>>();
        let boxed = Box::new(GcBox {
            header: GcBoxHeader {
                marked: Cell::new(false),
                trace_fn: trace_box::<T>,
            },
            data,
        });
        let ptr = NonNull::from(Box::leak(boxed));
        self.objects.push(GcBoxPtr {
            ptr: ptr.cast::<()>(),
            drop_fn: drop_box::<T>,
            size,
        });
        self.bytes_allocated += size;
        Gc {
            ptr,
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
        self.bytes_allocated >= self.threshold
    }

    /// Number of mark-sweep collections performed by this heap.
    pub fn collection_count(&self) -> usize {
        self.collections
    }

    /// Runs a mark-sweep collection using `roots` as the root set.
    ///
    /// Every object reachable from `roots` survives; all others are dropped.
    pub fn collect<R: GcTrace>(&mut self, roots: &[R]) {
        for entry in &self.objects {
            let header = unsafe { &(*entry.ptr.cast::<GcBoxHeader>().as_ptr()) };
            header.marked.set(false);
        }
        let mut tracer = Tracer::new();
        for root in roots {
            root.trace(&mut tracer);
        }
        tracer.drain();
        self.sweep();
    }

    /// Frees every allocation in this heap, used when dropping the heap.
    pub fn clear(&mut self) {
        self.sweep();
    }

    fn sweep(&mut self) {
        let mut retained = Vec::with_capacity(self.objects.len());
        for entry in self.objects.drain(..) {
            let header = unsafe { &(*entry.ptr.cast::<GcBoxHeader>().as_ptr()) };
            if header.marked.get() {
                retained.push(entry);
            } else {
                unsafe { (entry.drop_fn)(entry.ptr) };
                self.bytes_allocated = self.bytes_allocated.saturating_sub(entry.size);
            }
        }
        self.objects = retained;
        self.collections += 1;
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
}
