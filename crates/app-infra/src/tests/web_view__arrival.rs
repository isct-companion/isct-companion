//! Opening pages one after another.
use super::*;
use std::sync::Mutex;

// Each page is waited for before the next opens, at most its limit; one whose
// navigation was not sent is not waited for.
#[tokio::test(start_paused = true)]
async fn pages_open_one_at_a_time_and_none_holds_the_rest_up() {
    let moves = PageMoves::default();
    let page = |generation| PageId {
        browser: BrowserId {
            site: "site",
            generation,
        },
        sequence: 0,
    };
    let (opened, arrived) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    let limit = Duration::from_secs(15);
    let started = tokio::time::Instant::now();
    let turns = moves.open_in_turn(
        limit,
        |done| {
            let next = done.len() as u64 + 1;
            opened.lock().unwrap().push(next);
            // The second was not sent.
            (next <= 3).then(|| (page(next), next != 2))
        },
        |page| arrived.lock().unwrap().contains(&page.browser.generation),
    );
    let first = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        moves.moved();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(*opened.lock().unwrap(), [1], "another page moved");
        arrived.lock().unwrap().push(1);
        moves.moved();
    };
    tokio::join!(turns, first);
    assert_eq!(*opened.lock().unwrap(), [1, 2, 3, 4]);
    assert_eq!(started.elapsed(), Duration::from_secs(2) + limit);
}
