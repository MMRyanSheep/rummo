use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::Poll;

/// Polls a bounded batch of futures concurrently, invoking `on_complete` as each resolves.
pub(crate) async fn run_concurrent_batch<F: Future + Unpin>(
    mut futures: Vec<F>,
    mut on_complete: impl FnMut(F::Output),
) {
    if futures.is_empty() {
        return;
    }
    poll_fn(|cx| {
        let mut index = 0;
        while index < futures.len() {
            match Pin::new(&mut futures[index]).poll(cx) {
                Poll::Ready(value) => {
                    drop(futures.swap_remove(index));
                    on_complete(value);
                }
                Poll::Pending => {
                    index += 1;
                }
            }
        }
        if futures.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

/// Polls a fixed slice of stack-pinned optional futures concurrently without heap allocation,
/// invoking `on_complete` as each resolves.
pub(crate) async fn run_concurrent_pinned<F: Future>(
    pending: &mut [Pin<&mut Option<F>>],
    mut on_complete: impl FnMut(F::Output),
) {
    poll_fn(|cx| {
        let mut any_pending = false;
        for slot in pending.iter_mut() {
            let Some(future) = slot.as_mut().as_pin_mut() else {
                continue;
            };
            match future.poll(cx) {
                Poll::Ready(value) => {
                    slot.set(None);
                    on_complete(value);
                }
                Poll::Pending => {
                    any_pending = true;
                }
            }
        }
        if any_pending {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Waker};

    use super::*;

    struct CountdownFuture {
        remaining_polls: usize,
        value: u8,
        drops: Arc<AtomicUsize>,
    }

    impl Future for CountdownFuture {
        type Output = u8;

        fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
            if self.remaining_polls == 0 {
                Poll::Ready(self.value)
            } else {
                self.remaining_polls -= 1;
                Poll::Pending
            }
        }
    }

    impl Drop for CountdownFuture {
        fn drop(&mut self) {
            self.drops.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn concurrent_batch_resolves_out_of_order_and_handles_early_drop() {
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);

        let empty_completed = RefCell::new(Vec::new());
        let mut empty_batch = Box::pin(run_concurrent_batch(
            Vec::<Pin<Box<dyn Future<Output = u8>>>>::new(),
            |value| empty_completed.borrow_mut().push(value),
        ));
        assert!(empty_batch.as_mut().poll(&mut cx).is_ready());
        assert!(empty_completed.borrow().is_empty());

        let drops = Arc::new(AtomicUsize::new(0));
        let completed = RefCell::new(Vec::new());
        let futures: Vec<Pin<Box<dyn Future<Output = u8>>>> = vec![
            Box::pin(CountdownFuture {
                remaining_polls: 2,
                value: 1,
                drops: Arc::clone(&drops),
            }),
            Box::pin(CountdownFuture {
                remaining_polls: 0,
                value: 2,
                drops: Arc::clone(&drops),
            }),
            Box::pin(CountdownFuture {
                remaining_polls: 1,
                value: 3,
                drops: Arc::clone(&drops),
            }),
        ];
        {
            let mut batch = Box::pin(run_concurrent_batch(futures, |value| {
                completed.borrow_mut().push(value);
            }));
            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*completed.borrow(), [2]);
            assert_eq!(drops.load(Ordering::Relaxed), 1);

            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*completed.borrow(), [2, 3]);
            assert_eq!(drops.load(Ordering::Relaxed), 2);

            assert!(batch.as_mut().poll(&mut cx).is_ready());
            assert_eq!(*completed.borrow(), [2, 3, 1]);
            assert_eq!(drops.load(Ordering::Relaxed), 3);
        }

        let cancel_drops = Arc::new(AtomicUsize::new(0));
        let partial = RefCell::new(Vec::new());
        let cancel_futures = vec![
            Box::pin(CountdownFuture {
                remaining_polls: 0,
                value: 4u8,
                drops: Arc::clone(&cancel_drops),
            }),
            Box::pin(CountdownFuture {
                remaining_polls: 3,
                value: 5u8,
                drops: Arc::clone(&cancel_drops),
            }),
        ];
        {
            let mut batch = Box::pin(run_concurrent_batch(cancel_futures, |value| {
                partial.borrow_mut().push(value);
            }));
            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*partial.borrow(), [4]);
            assert_eq!(cancel_drops.load(Ordering::Relaxed), 1);
        }
        assert_eq!(*partial.borrow(), [4]);
        assert_eq!(cancel_drops.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn concurrent_pinned_resolves_out_of_order_and_handles_early_drop() {
        use std::pin::pin;

        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);

        let empty_completed = RefCell::new(Vec::new());
        {
            let mut none_slots: [Pin<&mut Option<CountdownFuture>>; 2] = [pin!(None), pin!(None)];
            let mut batch = pin!(run_concurrent_pinned(&mut none_slots, |value| {
                empty_completed.borrow_mut().push(value);
            }));
            assert!(batch.as_mut().poll(&mut cx).is_ready());
        }
        assert!(empty_completed.borrow().is_empty());

        let drops = Arc::new(AtomicUsize::new(0));
        let completed = RefCell::new(Vec::new());
        {
            let mut slots = [
                pin!(Some(CountdownFuture {
                    remaining_polls: 2,
                    value: 1,
                    drops: Arc::clone(&drops),
                })),
                pin!(None),
                pin!(Some(CountdownFuture {
                    remaining_polls: 0,
                    value: 2,
                    drops: Arc::clone(&drops),
                })),
                pin!(Some(CountdownFuture {
                    remaining_polls: 1,
                    value: 3,
                    drops: Arc::clone(&drops),
                })),
            ];
            let mut batch = pin!(run_concurrent_pinned(&mut slots, |value| {
                completed.borrow_mut().push(value);
            }));
            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*completed.borrow(), [2]);
            assert_eq!(drops.load(Ordering::Relaxed), 1);

            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*completed.borrow(), [2, 3]);
            assert_eq!(drops.load(Ordering::Relaxed), 2);

            assert!(batch.as_mut().poll(&mut cx).is_ready());
            assert_eq!(*completed.borrow(), [2, 3, 1]);
            assert_eq!(drops.load(Ordering::Relaxed), 3);
        }

        let cancel_drops = Arc::new(AtomicUsize::new(0));
        let partial = RefCell::new(Vec::new());
        {
            let mut slots = [
                pin!(Some(CountdownFuture {
                    remaining_polls: 0,
                    value: 4,
                    drops: Arc::clone(&cancel_drops),
                })),
                pin!(Some(CountdownFuture {
                    remaining_polls: 3,
                    value: 5,
                    drops: Arc::clone(&cancel_drops),
                })),
            ];
            let mut batch = pin!(run_concurrent_pinned(&mut slots, |value| {
                partial.borrow_mut().push(value);
            }));
            assert!(batch.as_mut().poll(&mut cx).is_pending());
            assert_eq!(*partial.borrow(), [4]);
            assert_eq!(cancel_drops.load(Ordering::Relaxed), 1);
        }
        assert_eq!(*partial.borrow(), [4]);
        assert_eq!(cancel_drops.load(Ordering::Relaxed), 2);
    }
}
