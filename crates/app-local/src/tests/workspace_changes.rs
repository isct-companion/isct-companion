use super::*;

/// The first background change goes out at once; the rest of its window is
/// merged per source and delivered when the window ends; a quiet window
/// lets the next change through at once again.
#[test]
fn bursts_are_delivered_once_per_window_and_source() {
    let window = Duration::from_millis(400);
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let sink = delivered.clone();
    let coalescer = Coalescer::new(window, move |source, changes| {
        sink.lock().unwrap().push((source, changes));
    });
    let taken = || std::mem::take(&mut *delivered.lock().unwrap());
    use WorkspaceChange::*;
    use WorkspaceChangeSource::{ReferencePull, SchoolPull};

    coalescer.push(SchoolPull, [Courses].into());
    assert_eq!(taken(), [(SchoolPull, vec![Courses])]);

    coalescer.push(SchoolPull, [Grades].into());
    coalescer.push(ReferencePull, [Calendar].into());
    coalescer.push(SchoolPull, [Courses, Freshness].into());
    assert!(taken().is_empty(), "held until the window ends");

    std::thread::sleep(window * 2);
    assert_eq!(
        taken(),
        [
            (SchoolPull, vec![Courses, Grades, Freshness]),
            (ReferencePull, vec![Calendar]),
        ]
    );

    // The trailing delivery opened a window; once it passes quietly, the
    // trailing thread has ended and the next change is not held.
    std::thread::sleep(window * 2);
    assert!(taken().is_empty());
    coalescer.push(SchoolPull, [Exams].into());
    assert_eq!(taken(), [(SchoolPull, vec![Exams])]);
}
