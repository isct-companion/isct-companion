import SwiftUI
import TipKit

// First-run guidance (slotledger `approach/first-launch`): one welcome sheet,
// then TipKit's one-time tips beside the controls they explain, at most one
// new tip a day (`.daily`, as desktop and Android). TipKit owns display
// frequency and persistence; tips wait until the sheet is closed.

enum Guide {
    /// Whether the welcome sheet was closed on this device.
    static let welcomeKey = "guide.welcome"
    /// Set by "Show welcome and tips again"; TipKit can only forget seen tips
    /// before it is configured, so the reset happens at the next launch.
    static let resetKey = "guide.resetTips"

    /// Tips stay hidden until the welcome sheet is gone.
    @Parameter static var welcomed: Bool = false

    static func configure() {
        if UserDefaults.standard.bool(forKey: resetKey) {
            try? Tips.resetDatastore()
            UserDefaults.standard.removeObject(forKey: resetKey)
        }
        try? Tips.configure([.displayFrequency(.daily)])
        welcomed = UserDefaults.standard.bool(forKey: welcomeKey)
    }

    static func showAgain() {
        UserDefaults.standard.set(false, forKey: welcomeKey)
        UserDefaults.standard.set(true, forKey: resetKey)
        welcomed = false
    }
}

/// The one gesture 時間割 has no button for; weeks and the export are in its
/// header.
struct TimetableMarkTip: Tip {
    var title: Text { Text(t("timetable.longPressAClassTo")) }
    var image: Image? { Image(systemName: "hand.draw") }
    var rules: [Rule] { #Rule(Guide.$welcomed) { $0 == true } }
}

struct LessonMarkTip: Tip {
    /// The same guide id as the desktop and Android tips.
    var id: String { "lesson-mark" }
    var title: Text { Text(t("guide.todaysLesson")) }
    var message: Text? { Text(t("guide.longPressALessonTo")) }
    var image: Image? { Image(systemName: "hand.tap") }
    var rules: [Rule] { #Rule(Guide.$welcomed) { $0 == true } }
}

/// The first open: the two language choices people did not know were
/// separate, then the way on to the school account.
struct WelcomeSheet: View {
    let connect: () -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    AppLanguagePicker {
                        Text(t("common.appLanguage"))
                    }
                    .pickerStyle(.segmented)
                    .listRowBackground(Theme.surface)
                } header: {
                    VStack(alignment: .leading, spacing: Theme.space4) {
                        Text(t("common.welcomeIntro"))
                            .font(.subheadline)
                            .foregroundStyle(Theme.muted)
                            .textCase(nil)
                        Text(t("common.appLanguage"))
                    }
                }
                Section {
                    CourseLanguagePicker {
                        Text(t("common.courseAndSyllabusLanguage"))
                    }
                    .pickerStyle(.segmented)
                    .listRowBackground(Theme.surface)
                } header: {
                    Text(t("common.courseAndSyllabusLanguage"))
                }
                Section {
                    if model.needsAccount {
                        Button {
                            dismiss()
                            connect()
                        } label: {
                            Text(t("common.connectSchoolAccounts"))
                                .font(.body.weight(.semibold))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(CapsuleButtonStyle())
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets())
                    }
                }
            }
            .themedList()
            .navigationTitle(t("common.welcomeToIsctCompanion"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t(model.needsAccount ? "common.later" : "common.done")) { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}
