//! What a course, one of its meetings and a membership say of themselves.
use crate::error::RuleError;
use crate::rooms::{RoomText, Rooms};
use crate::text::locale::Localized;
use crate::workspace::contracts::{
    Course, CreditSplit, InstructionLanguage, Meeting, MeetingRoomOverride, Membership,
    MembershipStatus, ScheduleEntry, SourceProvider, SourceRef, UntimedEntry,
};

impl SourceRef {
    pub fn of(provider: SourceProvider) -> Self {
        Self {
            provider,
            external_id: None,
            import_run_id: None,
            fetched_at: None,
            hash: None,
        }
    }
}

impl CreditSplit {
    pub fn total(&self) -> f64 {
        [self.lecture, self.exercise, self.lab].iter().sum()
    }
}

impl ScheduleEntry {
    /// The name its kind is stored by.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Weekly { .. } => "weekly",
            Self::Intensive(_) => "intensive",
            Self::Seminar(_) => "seminar",
            Self::Internship(_) => "internship",
            Self::OnDemand(_) => "on-demand",
            Self::Tba(_) => "tba",
            Self::RegistrationOnly(_) => "registration-only",
        }
    }

    /// What the entry says when it is not weekly.
    fn untimed(&self) -> Option<&UntimedEntry> {
        match self {
            Self::Weekly { .. } => None,
            Self::Intensive(entry)
            | Self::Seminar(entry)
            | Self::Internship(entry)
            | Self::OnDemand(entry)
            | Self::Tba(entry)
            | Self::RegistrationOnly(entry) => Some(entry),
        }
    }

    pub(crate) fn room(&self) -> Option<&Localized> {
        match self {
            Self::Weekly { room, .. } => room.as_ref(),
            untimed => untimed.untimed()?.room.as_ref(),
        }
    }

    pub(crate) fn without_room(&self) -> Self {
        let mut entry = self.clone();
        match &mut entry {
            Self::Weekly { room, .. }
            | Self::Intensive(UntimedEntry { room, .. })
            | Self::Seminar(UntimedEntry { room, .. })
            | Self::Internship(UntimedEntry { room, .. })
            | Self::OnDemand(UntimedEntry { room, .. })
            | Self::Tba(UntimedEntry { room, .. })
            | Self::RegistrationOnly(UntimedEntry { room, .. }) => *room = None,
        }
        entry
    }

    /// Whether two entries are one slot, which the syllabus lists once for each
    /// room.
    pub(crate) fn same_slot(&self, other: &Self) -> bool {
        let slot = |entry: &Self| match entry {
            Self::Weekly { day, periods, .. } => (Some(*day), Some(*periods), None),
            untimed => {
                let entry = untimed.untimed();
                let periods = entry.and_then(|entry| entry.periods);
                (None, periods, entry.and_then(|entry| entry.label.clone()))
            }
        };
        self.kind() == other.kind() && slot(self) == slot(other)
    }
}

impl InstructionLanguage {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
            Self::JaEn => "ja-en",
            Self::Other => "other",
        }
    }
}

impl Course {
    /// The person's own course, which no school publishes.
    pub fn is_own(&self) -> bool {
        self.source.provider == SourceProvider::Manual
    }

    /// How a room of `course` shows: the person typed those of their own
    /// courses, the school printed every other.
    pub(crate) fn room(&self, rooms: &Rooms, raw: &str) -> RoomText {
        if self.is_own() {
            RoomText::typed(raw)
        } else {
            rooms.printed(raw)
        }
    }

    /// The class dates the person added (`AddClassDate`).
    pub fn extra_classes(&self) -> &[String] {
        let overrides = self.overrides.as_ref();
        overrides
            .and_then(|overrides| overrides.extra_classes.as_deref())
            .unwrap_or_default()
    }

    /// The person's rooms for weekly slots of a school course.
    pub(crate) fn room_overrides(&self) -> &[MeetingRoomOverride] {
        let overrides = self.overrides.as_ref();
        overrides
            .and_then(|overrides| overrides.rooms.as_deref())
            .unwrap_or_default()
    }
}

impl Membership {
    /// The person did not withdraw from the course. Rules ask
    /// `course_scope::enrolments`.
    pub(crate) fn enrolled(&self) -> bool {
        self.status != MembershipStatus::Withdrawn
    }

    /// The person put the course on the quarter's timetable, no school did.
    pub fn is_manual(&self) -> bool {
        self.evidence.provider == SourceProvider::Manual
    }
}

impl Meeting {
    /// The first and last period, which follow one another; none for a
    /// meeting with a clock of its own.
    pub(crate) fn period_range(&self) -> Result<Option<[u8; 2]>, RuleError> {
        let (Some(first), Some(last)) = (self.periods.first(), self.periods.last()) else {
            return Ok(None);
        };
        let unbroken = self
            .periods
            .windows(2)
            .all(|pair| pair[1] == pair[0].saturating_add(1));
        if !unbroken {
            return Err(RuleError::InvalidInput(
                "Meeting periods must be a contiguous ascending range.".into(),
            ));
        }
        Ok(Some([*first, *last]))
    }

    /// The school's room, whoever's room the meeting shows.
    pub(crate) fn school_room(&self) -> &str {
        self.school_room.as_deref().unwrap_or(&self.room)
    }
}
