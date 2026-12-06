import IsctCore
import SwiftUI
import UIKit

/// Text metrics of a timetable block. Columns are about 60 pt wide, so the
/// title takes every line the block's height leaves above the room line.
enum BlockText {
    static let padding: CGFloat = Theme.space2
    static let spacing: CGFloat = Theme.space1
    /// `.caption2`, not `.caption`: SwiftUI's Text ignores a paragraph style's
    /// `hyphenationFactor`, so a smaller face is what keeps English words
    /// ("Assembly") whole in a ~60 pt column more often.
    static let titleFont = Font.block
    static let roomFont = Font.block

    /// Title lines left between the header tag and footer, at least one.
    static func titleLines(height: CGFloat, tagged: Bool, footer: Bool) -> Int {
        let line = UIFont.preferredFont(forTextStyle: .caption2).lineHeight
        let taken = CGFloat((tagged ? 1 : 0) + (footer ? 1 : 0))
        return max(1, Int(((height - taken * (line + spacing) - 2 * padding) / line).rounded(.down)))
    }

    /// The first of several rooms joined by commas.
    static func firstRoom(_ room: String) -> String {
        room.split(whereSeparator: { ",、，".contains($0) }).first
            .map { $0.trimmingCharacters(in: .whitespaces) } ?? room
    }
}

/// 試験 above an exam block's title, solid in the course colour; a quiz's
/// 小テスト is outlined (slotledger `approach/timetable-exam-emphasis`).
struct ExamTag: View {
    let quiz: Bool
    let tint: Color

    var body: some View {
        Tag(text: quiz ? t("common.quiz") : t("common.exam"), style: quiz ? .outline : .solid,
            ink: quiz ? Theme.courseInk(tint) : tint)
    }
}

/// Long press on a class or exam: mark this one session as an exam, a quiz
/// or 休講 (Core's `MarkSession`). Core's `Occurrence.mark` is checked;
/// choosing it again sends `class`, and Core decides whether that clears the
/// mark.
private struct SessionMarks: ViewModifier {
    let block: Occurrence
    let isLocked: Bool
    let editCourse: ((String) -> Void)?
    let deleteCourse: ((String) -> Void)?
    @Environment(AppModel.self) private var model

    private var isJa: Bool { Localizer.shared.locale.identifier.hasPrefix("ja") }

    private var marks: [(SessionMark, String, String)] {
        [(.exam, "exam", t("common.markAsExam")), (.quiz, "quiz", t("common.markAsQuiz")),
         (.cancelled, "cancelled", t("common.markAsCancelled"))]
    }

    func body(content: Content) -> some View {
        content.contextMenu {
            if block.mark != nil {
                Section(t("timetable.thisLesson")) {
                    ForEach(marks, id: \.1) { mark, value, label in
                        Toggle(label, isOn: Binding(
                            get: { block.mark == mark },
                            set: { _ in
                                let next = block.mark == mark ? "class" : value
                                Task { await model.markSession(block.key, next) }
                            }
                        ))
                    }
                }
            }
            if let courseId = block.courseId {
                if isLocked {
                    Section {
                        Button {} label: {
                            Label(isJa ? "教務データ（ロック中）" : "School course (Locked)", systemImage: "lock.fill")
                        }
                        .disabled(true)
                    }
                } else {
                    Section {
                        if let editCourse {
                            Button(isJa ? "講義を編集" : "Edit course", systemImage: "pencil") {
                                editCourse(courseId)
                            }
                        }
                        if let deleteCourse {
                            Button(isJa ? "講義を削除" : "Delete course", systemImage: "trash", role: .destructive) {
                                deleteCourse(courseId)
                            }
                        }
                    }
                }
            }
        }
    }
}

extension View {
    @ViewBuilder
    /// Core leaves `mark` empty on a block that takes none.
    func sessionMarks(
        _ block: Occurrence,
        isLocked: Bool = false,
        editCourse: ((String) -> Void)? = nil,
        deleteCourse: ((String) -> Void)? = nil
    ) -> some View {
        if block.mark != nil || block.courseId != nil {
            modifier(SessionMarks(block: block, isLocked: isLocked, editCourse: editCourse, deleteCourse: deleteCourse))
        } else {
            self
        }
    }
}

extension TimetableScreen {
    /// One block (slotledger `approach/timetable-*`): a solid course fill,
    /// deeper for an exam; a ring only for the class in progress; an exam or
    /// quiz tag above the title; a class that does not take place striped.
    func blockView(
        _ block: Occurrence, height: CGFloat, narrow: Bool,
        isLocked: Bool,
        openExam: @escaping (Occurrence) -> Void,
        editEvent: @escaping (Occurrence) -> Void,
        deleteEvent: @escaping (Occurrence) -> Void,
        editCourse: @escaping (String) -> Void,
        deleteCourse: @escaping (String) -> Void
    ) -> some View {
        let planned = block.planned == true
        let cancelled = block.cancelled == true
        let exam = block.kind == .exam && !cancelled
        let quiz = exam && block.quiz == true
        let current = isCurrent(block)
        let tint = Color(hex: block.color)
        let shape = RoundedRectangle(cornerRadius: Theme.radiusBlock, style: .continuous)
        let snapped = block.grid.map { $0.startTime != block.startTime || $0.endTime != block.endTime } ?? false
        let compactNotice = !narrow && snapped && block.usualRoom != nil
        let tagged = exam && !narrow && !compactNotice
        let opensExam = exam && (narrow || snapped || block.usualRoom != nil)
        let content = VStack(alignment: .leading, spacing: BlockText.spacing) {
            if tagged {
                HStack(spacing: 3) {
                    ExamTag(quiz: quiz, tint: tint)
                    if block.sourceChanged == true {
                        Image(systemName: "exclamationmark.circle.fill")
                            .foregroundStyle(Theme.warn)
                            .accessibilityLabel(t("common.timetableChanged"))
                    }
                }
                .font(BlockText.titleFont)
            }
            if compactNotice {
                HStack(spacing: BlockText.spacing) {
                    Image(systemName: "mappin")
                        .foregroundStyle(Theme.warn)
                    Text(block.title).lineLimit(1)
                }
                .font(BlockText.titleFont)
                .layoutPriority(1)
            } else {
                Text(block.title)
                    .strikethrough(cancelled)
                    .font(BlockText.titleFont)
                    .lineLimit(BlockText.titleLines(height: height, tagged: tagged, footer: !narrow))
            }
            if !narrow {
                Spacer(minLength: 0)
                footer(block, planned: planned, cancelled: cancelled, snapped: snapped)
                    .font(BlockText.roomFont)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
                    .layoutPriority(compactNotice ? 1 : 0)
            }
        }
        .foregroundStyle(cancelled ? Theme.muted : Theme.courseInk(tint))
        .padding(BlockText.padding)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .frame(height: height, alignment: .topLeading)
        .clipShape(shape)
        .background {
            if cancelled {
                shape.fill(Theme.mix(Theme.muted, 0.10, into: Theme.surface))
                    .overlay { Stripes().clipShape(shape) }
            } else if planned {
                shape.fill(Theme.surface)
            } else {
                shape.fill(Theme.mix(tint, exam && !quiz ? Theme.tintExam : Theme.tintFill, into: Theme.surface))
            }
        }
        .overlay {
            if current && !cancelled {
                shape.stroke(tint, lineWidth: 2)
            } else if planned && !cancelled {
                shape.stroke(Theme.mix(tint, 0.45, into: Theme.surface), lineWidth: 1.5)
            }
        }
        .overlay(alignment: .topTrailing) {
            if isLocked && !narrow {
                Image(systemName: "lock.fill")
                    .font(.system(size: 8, weight: .semibold))
                    .foregroundStyle((cancelled ? Theme.muted : Theme.courseInk(tint)).opacity(0.55))
                    .padding(4)
                    .accessibilityHidden(true)
            }
        }
        .contentShape(shape)
        .padding(.horizontal, Theme.space1)
        return Group {
            if opensExam {
                Button { openExam(block) } label: { content }
                    .buttonStyle(PressableStyle())
                    .courseZoomSource(block.key)
                    .accessibilityLabel(Text(TimetableExamSelection(block: block).accessibilityText))
            } else if let id = block.courseId {
                NavigationLink(value: CourseRoute(id: id, zoom: block.key)) { content }
                    .buttonStyle(PressableStyle())
                    .courseZoomSource(block.key)
            } else if block.kind == .event {
                Button { editEvent(block) } label: { content }
                    .buttonStyle(PressableStyle())
                    .contextMenu {
                        Button(t("courses.editWeeklyEvent"), systemImage: "pencil") { editEvent(block) }
                        Button(t("courses.deleteEvent"), systemImage: "trash", role: .destructive) { deleteEvent(block) }
                    }
            } else {
                content
            }
        }
        .sessionMarks(block, isLocked: isLocked, editCourse: editCourse, deleteCourse: deleteCourse)
    }

    @ViewBuilder
    private func footer(_ block: Occurrence, planned: Bool, cancelled: Bool, snapped: Bool) -> some View {
        if planned {
            Text(t("timetable.planned"))
        } else if cancelled {
            Text(t("common.noClass"))
        } else if snapped {
            Text("\(Self.clock(block.startTime))–\(Self.clock(block.endTime))").monospacedDigit()
        } else if block.usualRoom != nil {
            Tag(text: block.room, ink: Theme.warn, fill: Theme.warnSoft, fitsWidth: true)
        } else {
            Text(BlockText.firstRoom(block.room))
        }
    }

    /// "09:30" as 9:30, as the period column writes times.
    private static func clock(_ time: String) -> String {
        time.replacingOccurrences(of: "^0", with: "", options: .regularExpression)
    }
}

/// Diagonal stripes on a class that does not take place.
private struct Stripes: View {
    var body: some View {
        Canvas { context, size in
            var path = Path()
            var x: CGFloat = -size.height
            while x < size.width {
                path.move(to: CGPoint(x: x, y: size.height))
                path.addLine(to: CGPoint(x: x + size.height, y: 0))
                x += 8
            }
            context.stroke(path, with: .color(Theme.line), lineWidth: 3)
        }
        .allowsHitTesting(false)
    }
}
