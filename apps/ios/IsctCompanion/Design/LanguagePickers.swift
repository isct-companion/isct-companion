import SwiftUI

struct AppLanguagePicker<Content: View>: View {
    @ViewBuilder var label: Content
    @Environment(AppModel.self) private var model

    var body: some View {
        Picker(selection: Binding(
            get: { model.preferences?.locale ?? "en" },
            set: { value in Task { await model.setPreference(.locale(value: value)) } }
        )) {
            Text(verbatim: "English").tag("en")
            Text(verbatim: "日本語").tag("ja")
            Text(verbatim: "中文").tag("zh")
        } label: { label }
    }
}

struct CourseLanguagePicker<Content: View>: View {
    @ViewBuilder var label: Content
    @Environment(AppModel.self) private var model

    var body: some View {
        Picker(selection: Binding(
            get: { model.preferences?.contentLanguage ?? "auto" },
            set: { value in Task { await model.setPreference(.contentLanguage(value: value)) } }
        )) {
            Text(t("common.automatic")).tag("auto")
            Text(verbatim: "English").tag("en")
            Text(verbatim: "日本語").tag("ja")
        } label: { label }
    }
}
