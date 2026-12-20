use super::*;

#[tokio::test]
async fn foreground_waiters_take_the_next_small_lane() {
    let pool = Arc::new(SmallPool::default());
    let tasks = RuntimeTasks::default();
    let mut permits = Vec::new();
    for _ in 0..4 {
        permits.push(pool.acquire(false, &tasks).await.unwrap());
    }
    let order = Arc::new(Mutex::new(Vec::new()));
    let background = tokio::spawn({
        let pool = pool.clone();
        let tasks = tasks.clone();
        let order = order.clone();
        async move {
            let _permit = pool.acquire(false, &tasks).await.unwrap();
            order.lock().unwrap().push("background");
        }
    });
    let foreground = tokio::spawn({
        let pool = pool.clone();
        let tasks = tasks.clone();
        let order = order.clone();
        async move {
            let _permit = pool.acquire(true, &tasks).await.unwrap();
            order.lock().unwrap().push("foreground");
        }
    });
    loop {
        if pool
            .state
            .lock()
            .is_ok_and(|state| state.foreground_waiters == 1)
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    permits.pop();
    foreground.await.unwrap();
    permits.pop();
    background.await.unwrap();
    assert_eq!(*order.lock().unwrap(), ["foreground", "background"]);
}
