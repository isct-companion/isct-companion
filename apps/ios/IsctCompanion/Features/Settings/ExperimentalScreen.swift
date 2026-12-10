import IsctCore
import SwiftUI

/// 設定's experimental features (slotledger `hwaekz`), each off until the
/// person turns it on: for now the app's own look for the school sites
/// with the person's CSS and script on top, which Core applies.
struct ExperimentalScreen: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        List {
            Section {
                EmptyView()
            } footer: {
                VStack(alignment: .leading, spacing: Theme.space3) {
                    Text(t("settings.experimental.description"))
                    Text(t("settings.extensions.siteStylesDescription"))
                }
            }
            ForEach(model.preferences?.siteStyles ?? [], id: \.site) { style in
                SiteStyleSection(style: style)
            }
        }
        .themedList()
        .navigationTitle(t("settings.experimental.title"))
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// One kind of page: its switch applies at once; the text is saved with Save.
private struct SiteStyleSection: View {
    let style: SiteStyle
    @Environment(AppModel.self) private var model
    @State private var css = ""
    @State private var js = ""

    private var name: String {
        switch style.site {
        case .portal: t("app.schoolPortals")
        case .lms: t("web.site.scienceLms")
        case .syllabus: t("common.syllabus")
        }
    }

    var body: some View {
        Section {
            Toggle(name, isOn: Binding(
                get: { style.on },
                set: { on in Task { await model.setPreference(.siteStylesOn(site: style.site, on: on)) } }))
            editor("CSS", text: $css)
            editor("JavaScript", text: $js)
            Button(t("common.save")) {
                Task { await model.setPreference(.siteStyles(site: style.site, css: css, js: js)) }
            }
            .disabled(css == style.css && js == style.js)
        } header: {
            Text(t("settings.extensions.siteStylesScripts"))
        }
        .onAppear {
            css = style.css
            js = style.js
        }
        .onChange(of: style.css) { _, saved in css = saved }
        .onChange(of: style.js) { _, saved in js = saved }
    }

    private func editor(_ label: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: Theme.space2) {
            Text(label).font(.footnote).foregroundStyle(Theme.muted)
            TextEditor(text: text)
                .font(.footnote.monospaced())
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .frame(minHeight: 88)
        }
    }
}
