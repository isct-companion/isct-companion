//! The order and the bounds of the calls to the shared store.
use super::{test_support::WebStore, *};

// The queue never moves past a call the platform has not answered: the
// caller stops waiting at its own limit, the store becomes unusable after
// WEB_STORE_LIMIT, and the clear queued behind runs only once the write
// answers. A write queued before admission closed is dropped.
#[tokio::test(start_paused = true)]
async fn the_web_queue_never_lets_a_later_call_overtake_an_unanswered_one() {
    let store = WebStore::shut();
    let queue = StoreQueue::default();
    assert!(queue.attach(store.clone()));
    let tasks = RuntimeTasks::default();
    let write = |current: bool| {
        let cookies = vec![WebCookie {
            url: "https://site.test/".into(),
            set_cookie: "session=t1; Path=/; Secure".into(),
        }];
        queue.write(&tasks, cookies, Box::new(move || current))
    };
    let mut first = write(true);
    assert!(
        tokio::time::timeout(WEB_STORE_LIMIT / 2, &mut first)
            .await
            .is_err(),
        "the caller stops waiting; the write stays queued"
    );
    queue.close_admission();
    let mut clear = queue.clear(&tasks);
    tokio::time::sleep(WEB_STORE_LIMIT).await;
    assert!(!queue.usable(), "past its limit the store takes no write");
    let refused = write(true);
    assert_eq!(refused.await.unwrap(), Err(StoreError::Unavailable));
    assert!(
        tokio::time::timeout(Duration::from_secs(60), &mut clear)
            .await
            .is_err(),
        "the clear waits behind the unanswered write"
    );
    assert_eq!(*store.clears.lock().unwrap(), 0);
    store.release();
    assert_eq!(first.await.unwrap(), Ok(()));
    assert_eq!(clear.await.unwrap(), Ok(()));
    assert_eq!(*store.calls.lock().unwrap(), ["write", "clear"]);
    assert_eq!(queue.storage(), 1, "a confirmed clear moves the store on");
    assert!(queue.usable());

    // Queued under the old admission, or no longer the write to make:
    // answered without reaching the platform.
    let stale = write(true);
    queue.close_admission();
    assert_eq!(stale.await.unwrap(), Err(StoreError::Stale));
    let replaced = write(false);
    assert_eq!(replaced.await.unwrap(), Err(StoreError::Stale));
    assert_eq!(store.writes.lock().unwrap().len(), 1);
}

// Core's shutdown ends the queue at once when it is idle, and waits for a
// call the platform was handed only until that call's limit.
#[tokio::test(start_paused = true)]
async fn the_web_queue_ends_with_core() {
    let idle = StoreQueue::default();
    idle.attach(WebStore::open());
    let tasks = RuntimeTasks::default();
    let written = idle.write(&tasks, Vec::new(), Box::new(|| true));
    assert_eq!(written.await.unwrap(), Ok(()));
    let started = tokio::time::Instant::now();
    tasks.close();
    tasks.wait().await;
    assert_eq!(started.elapsed(), Duration::ZERO);

    let busy = StoreQueue::default();
    busy.attach(WebStore::shut());
    let tasks = RuntimeTasks::default();
    let _pending = busy.write(&tasks, Vec::new(), Box::new(|| true));
    tokio::task::yield_now().await;
    let started = tokio::time::Instant::now();
    tasks.close();
    tasks.wait().await;
    assert_eq!(started.elapsed(), WEB_STORE_LIMIT);
}
