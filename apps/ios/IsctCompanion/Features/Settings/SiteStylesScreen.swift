import IsctCore
import SwiftUI

/// The school sites the app restyles, each off until the person turns it on.
/// One row a site, whose page holds the rest; the desktop edits the source.
struct SiteStylesScreen: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let styles = model.preferences?.siteStyles ?? []
        List {
            Section {
                Toggle(t("settings.siteStyles.all"), isOn: Binding(
                    get: { !styles.isEmpty && styles.allSatisfy(\.on) },
                    set: { on in Task { await model.setPreference(.allSiteStylesOn(on: on)) } }))
            }
            Section {
                ForEach(styles, id: \.site) { style in
                    NavigationLink(value: SettingsRoute.siteStyle(style.site)) {
                        LabeledContent(WebRouter.name(style.site),
                                       value: t(style.on ? "settings.extensions.on" : "settings.main.off"))
                    }
                }
            } footer: {
                Text(t("settings.siteStyles.help"))
            }
        }
        .themedList()
        .navigationTitle(t("settings.siteStyles.title"))
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// One site: its switch, and Reset, which drops what the person saved for it
/// on the desktop and brings the app's look back.
struct SiteStyleScreen: View {
    let site: SchoolSite
    @Environment(AppModel.self) private var model

    var body: some View {
        List {
            if let style = model.preferences?.siteStyles.first(where: { $0.site == site }) {
                Section {
                    Toggle(t("settings.siteStyles.title"), isOn: Binding(
                        get: { style.on },
                        set: { on in Task { await model.setPreference(.siteStylesOn(site: site, on: on)) } }))
                }
                Section {
                    Button(t("settings.siteStyles.reset"), role: .destructive) {
                        model.notices.confirm(title: t("settings.siteStyles.resetAsk", ["name": WebRouter.name(site)]),
                                              action: t("settings.siteStyles.reset"), destructive: true) {
                            Task { await model.setPreference(.siteStyles(site: site, css: "", js: "")) }
                        }
                    }
                    .disabled(!style.edited)
                } footer: {
                    Text(t("settings.siteStyles.own"))
                }
            }
        }
        .themedList()
        .navigationTitle(WebRouter.name(site))
        .navigationBarTitleDisplayMode(.inline)
    }
}
