//! Reusable migration checks against real stores. The scenario owns the old
//! writer, current intents and observable state. This module owns device
//! lifetimes, supported interleavings and convergence.
use super::{replica_of, DataStore, ReadBack, Value, WorkspaceService};
use app_local::store::WorkspaceChangeSource::CloudSync;
use app_rules::merge::cloud;
use proptest::prelude::*;
use std::fmt::Debug;

const ORDER: [usize; 3] = [0, 1, 2];
pub(super) const DEVICES: usize = ORDER.len();

#[derive(Debug)]
pub(super) enum Step<Old, New> {
    Old(usize, Old),
    Upgrade(usize),
    New(usize, New),
    Sync(usize, usize),
    Reopen(usize),
}

pub(super) fn step<O: Strategy, N: Strategy>(
    old: O,
    new: N,
) -> impl Strategy<Value = Step<O::Value, N::Value>> {
    let device = 0..DEVICES;
    prop_oneof![
        3 => (device.clone(), old).prop_map(|(d, k)| Step::Old(d, k)),
        2 => device.clone().prop_map(Step::Upgrade),
        3 => (device.clone(), new).prop_map(|(d, k)| Step::New(d, k)),
        3 => (device.clone(), device.clone()).prop_map(|(a, b)| Step::Sync(a, b)),
        1 => device.prop_map(Step::Reopen),
    ]
}

pub(super) fn config() -> ProptestConfig {
    ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(12),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

pub(super) struct Migration<Old, New, View> {
    pub old: fn(Old, &mut Value, &str, &str) -> bool,
    pub edit: fn(&WorkspaceService, New),
    pub read: fn(&ReadBack) -> View,
}

impl<Old, New: Clone, View: Debug + PartialEq> Migration<Old, New, View> {
    pub(super) fn check(&self, base: &Value, steps: Vec<Step<Old, New>>, (i, next): (usize, New)) {
        let mut clock =
            chrono::DateTime::parse_from_rfc3339(base["exportedAt"].as_str().unwrap()).unwrap();
        let mut a = Replicas::new(self.read);
        a.copies.extend(ORDER.map(|_| Replica::Old(base.clone())));
        for step in steps {
            match step {
                // No editing with the old app after any device upgrades (slotledger 7crxyp).
                Step::Old(_, _) if a.copies.iter().any(|copy| matches!(copy, Replica::New(_))) => {}
                Step::Old(i, edit) => {
                    clock += chrono::TimeDelta::milliseconds(1);
                    if let Replica::Old(doc) = &mut a.copies[i] {
                        (self.old)(edit, doc, &clock.to_rfc3339(), &format!("device-{i}"));
                    }
                }
                Step::Upgrade(i) => a.upgrade(i),
                Step::New(i, edit) => {
                    if let Replica::New(service) = &a.copies[i] {
                        (self.edit)(service, edit);
                    }
                }
                Step::Sync(from, to) => a.sync(from, to),
                Step::Reopen(i) => a.reopen(i),
            }
        }

        let mut b = a.fork();
        let mut reverse = ORDER;
        reverse.reverse();
        let first = a.settle(ORDER);
        assert_eq!(first, b.settle(reverse), "sync order changed the result");
        a.sync_all(ORDER);
        a.reopen(i);
        assert_eq!(
            first,
            a.agreed(),
            "repeated sync and reopen changed the result"
        );
        for world in [&a, &b] {
            (self.edit)(world.copies[i].service(), next.clone());
        }
        assert_eq!(
            a.settle(ORDER),
            b.settle(ORDER),
            "the same next edit diverged"
        );
    }
}

enum Replica {
    Old(Value),
    New(WorkspaceService),
}

impl Replica {
    fn service(&self) -> &WorkspaceService {
        let Self::New(service) = self else {
            panic!("device has not upgraded")
        };
        service
    }

    fn export(&self) -> Value {
        match self {
            Self::Old(doc) => doc.clone(),
            Self::New(service) => service.store.export_document().unwrap(),
        }
    }
}

struct Replicas<View> {
    read: fn(&ReadBack) -> View,
    copies: Vec<Replica>,
    folders: Vec<std::path::PathBuf>,
}

impl<View: Debug + PartialEq> Replicas<View> {
    fn new(read: fn(&ReadBack) -> View) -> Self {
        Self {
            read,
            copies: Vec::new(),
            folders: Vec::new(),
        }
    }

    fn import(&mut self, doc: &Value) -> WorkspaceService {
        let service = replica_of("migration", doc);
        self.folders.push(service.store.directory().to_owned());
        service
    }

    fn fork(&self) -> Self {
        let mut other = Self::new(self.read);
        for copy in &self.copies {
            let replica = match copy {
                Replica::Old(doc) => Replica::Old(doc.clone()),
                Replica::New(_) => Replica::New(other.import(&copy.export())),
            };
            other.copies.push(replica);
        }
        other
    }

    fn upgrade(&mut self, i: usize) {
        if let Replica::Old(doc) = &self.copies[i] {
            self.copies[i] = Replica::New(self.import(&doc.clone()));
        }
    }

    fn sync(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        let doc = self.copies[from].export();
        let upgraded = matches!(self.copies[from], Replica::New(_));
        match &mut self.copies[to] {
            Replica::Old(_) if upgraded => {} // Old apps cannot read a newer schema.
            Replica::Old(held) => *held = cloud::merge(held, &doc),
            Replica::New(service) => {
                service.store.merge_cloud_data(&doc, CloudSync).unwrap();
            }
        }
    }

    fn reopen(&mut self, i: usize) {
        let Replica::New(service) = &self.copies[i] else {
            return;
        };
        let dir = service.store.directory().to_owned();
        let before = (self.read)(&service.read_back().unwrap());
        drop(self.copies.remove(i));
        let (store, created) = DataStore::initialize_dir(dir).unwrap();
        assert!(!created);
        let reopened = WorkspaceService::new(store);
        assert_eq!(
            before,
            (self.read)(&reopened.read_back().unwrap()),
            "reopen on device {i}"
        );
        self.copies.insert(i, Replica::New(reopened));
    }

    fn sync_all(&mut self, order: [usize; DEVICES]) {
        for _ in 0..2 {
            for from in order {
                for to in order {
                    self.sync(from, to);
                }
            }
        }
    }

    fn settle(&mut self, order: [usize; DEVICES]) -> View {
        for i in order {
            self.upgrade(i);
        }
        self.sync_all(order);
        self.agreed()
    }

    fn agreed(&mut self) -> View {
        let read = |device: &WorkspaceService| (self.read)(&device.read_back().unwrap());
        let expected = read(self.copies[0].service());
        for (i, copy) in self.copies.iter().enumerate().skip(1) {
            assert_eq!(
                expected,
                read(copy.service()),
                "device {i} differs from device 0"
            );
        }
        let doc = self.copies[0].export();
        let fresh = self.import(&doc);
        assert_eq!(
            expected,
            (self.read)(&fresh.read_back().unwrap()),
            "fresh import"
        );
        expected
    }
}

impl<View> Drop for Replicas<View> {
    fn drop(&mut self) {
        // A long run opens thousands of databases. Close them before deleting their folders.
        self.copies.clear();
        for folder in &self.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}
