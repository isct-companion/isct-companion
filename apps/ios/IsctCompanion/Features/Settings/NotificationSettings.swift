import SwiftUI
import IsctCore
import UserNotifications

enum ReminderLeads {
    static func label(_ minutes: Int) -> String {
        if minutes == 1440 { return t("settings.notification.oneDayBefore") }
        if minutes % 1440 == 0 { return t("settings.notification.daysBefore", ["days": minutes / 1440]) }
        if minutes == 60 { return t("settings.notification.oneHourBefore") }
        if minutes % 60 == 0 { return t("settings.notification.hoursBefore", ["hours": minutes / 60]) }
        return t("settings.notification.minutesBefore", ["minutes": minutes])
    }

}

/// Reminder switches and their timings; the system permission is asked on the
/// first switch-on. The switches sync between devices but the permission is
/// this device's, so the screen shows the system's answer and offers the
/// desktop's test notification.
struct NotificationsScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.openURL) private var openURL
    @State private var denied = false
    @State private var tested = false

    var body: some View {
        // Core resolves every choice's default (`notification_preferences`).
        let choices = model.preferences?.notifications
        let leadOptions = model.preferences?.reminderLeadOptions
        Form {
            Group {
                Section {
                    Toggle(t("settings.main.remindMeBeforeClasses"), isOn: binding(choices?.classes == true) { .classes(on: $0) })
                    if choices?.classes == true, let choices, let leadOptions {
                        Picker(t("settings.main.remindMe"), selection: leadBinding(choices.classLeadMinutes) { .classLeadMinutes(minutes: $0) }) {
                            ForEach(leadOptions.classes.map(Int.init), id: \.self) { Text(ReminderLeads.label($0)).tag($0) }
                        }
                    }
                }
                Section {
                    Toggle(t("settings.main.remindMeBeforeExams"), isOn: binding(choices?.exams == true) { .exams(on: $0) })
                    if choices?.exams == true, let choices, let leadOptions {
                        Picker(t("settings.main.remindMe"), selection: leadBinding(choices.examLeadMinutes) { .examLeadMinutes(minutes: $0) }) {
                            ForEach(leadOptions.exams.map(Int.init), id: \.self) {
                                Text(ReminderLeads.label($0)).tag($0)
                            }
                        }
                    }
                    // Also decides Today's upcoming exams, so it stays while
                    // reminders are off and asks for no permission.
                    Toggle(isOn: Binding(
                        get: { choices?.quizzes == true },
                        set: { on in Task { await model.setPreference(.quizzes(on: on)) } })
                    ) {
                        Text(t("settings.main.countQuizzesAsExams"))
                        Text(t("settings.main.quizzesAppearInUpcomingExams"))
                    }
                }
                Section {
                    Toggle(t("settings.main.remindMeBeforeAssignmentDeadlines"), isOn: binding(choices?.assignments == true) { .assignments(on: $0) })
                    if choices?.assignments == true, let choices {
                        NavigationLink(value: SettingsRoute.assignmentLeads) {
                            LabeledContent(t("settings.main.remindMe")) {
                                Text(choices.assignmentLeadMinutes.map(Int.init).sorted(by: >).map(ReminderLeads.label).formatted(.list(type: .and).locale(Localizer.shared.locale)))
                                    .lineLimit(2)
                            }
                        }
                    }
                }
                Section {
                    LabeledContent(t("settings.main.testNotification")) {
                        Button(t("settings.notification.send")) {
                            Task {
                                let sent = await NotificationScheduler.sendTest()
                                model.refreshReminders()
                                denied = !sent
                                tested = sent
                            }
                        }
                    }
                    if denied, let url = URL(string: UIApplication.openNotificationSettingsURLString) {
                        Button(t("settings.main.openSettings")) { openURL(url) }
                    }
                } footer: {
                    if denied {
                        Text(t("settings.main.notificationsAreNotAllowedAllow"))
                            .foregroundStyle(Theme.danger)
                    } else if tested {
                        Text(t("settings.notification.testAcceptedOnPhone"))
                    }
                }
            }
            .themedRows()
        }
        .themedList()
        .navigationTitle(t("common.notifications"))
        .navigationBarTitleDisplayMode(.inline)
        // The answer can change in the Settings app while this screen is away.
        .task(id: scenePhase) {
            if scenePhase == .active {
                let status = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
                denied = status == .denied
            }
        }
    }

    /// A reminder switch; turning one on asks the system first and stores
    /// its answer with the switch.
    private func binding(_ current: Bool, _ change: @escaping (Bool) -> Preference) -> Binding<Bool> {
        Binding(
            get: { current },
            set: { on in
                Task {
                    guard on else { return await model.setPreference(change(false)) }
                    let granted = await NotificationScheduler.requestPermission()
                    denied = !granted
                    guard granted else { return }
                    await model.setPreferences([change(true), .notificationPermission(state: "granted")])
                }
            })
    }

    private func leadBinding(_ current: UInt32, _ change: @escaping (UInt32) -> Preference) -> Binding<Int> {
        Binding(
            get: { Int(current) },
            set: { minutes in Task { await model.setPreference(change(UInt32(minutes))) } })
    }
}

/// The desktop's multi-select of assignment reminder times: one to eight of
/// the offered leads, latest first.
struct AssignmentLeadsScreen: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let options = model.preferences?.reminderLeadOptions.assignments
        let chosen = model.preferences?.notifications.assignmentLeadMinutes ?? []
        Form {
            Group {
                Section {
                    if let options {
                        ForEach(options.presets, id: \.self) { minutes in
                            let on = chosen.contains(minutes)
                            Button {
                                toggle(minutes, in: chosen)
                            } label: {
                                HStack {
                                    Text(ReminderLeads.label(Int(minutes))).foregroundStyle(Theme.ink)
                                    Spacer()
                                    if on { Image(systemName: "checkmark").foregroundStyle(Theme.accent) }
                                }
                            }
                            .disabled(on ? chosen.count <= Int(options.minSelected) : chosen.count >= Int(options.maxSelected))
                        }
                    }
                } footer: {
                    if let options { Text(t("settings.main.remindsYouAtEveryTime", ["max": options.maxSelected])) }
                }
            }
            .themedRows()
        }
        .themedList()
        .sensoryFeedback(.selection, trigger: chosen)
        .navigationTitle(t("settings.notification.assignmentReminderTimes"))
        .navigationBarTitleDisplayMode(.inline)
    }

    private func toggle(_ minutes: UInt32, in chosen: [UInt32]) {
        let next = chosen.contains(minutes) ? chosen.filter { $0 != minutes } : chosen + [minutes]
        Task { await model.setPreference(.assignmentLeadMinutes(minutes: next)) }
    }
}
